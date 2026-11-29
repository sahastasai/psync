//! Plan = run (P5, the third point): with the `trace` feature, each region `#[psync::graph]`
//! rewrote records, as it runs, which statements ran, in which job and in which join. When an
//! instance of the region has run every one of its statements, the run is compared with the plan
//! the macro embedded (`__PSYNC_PLAN_<region>`), as `cargo psync check` compares the compiled
//! code with it. A run that differs panics, with both schedules, in the code that ran it.
//!
//! What the run says comes from the runtime, not from markers. Markers only name statements
//! (`stmt_at`) and say where a region starts (`region_at`). A statement's job is the job the
//! runtime was running when it ran (set by `MaybeDone::poll_step` for async jobs and by `par_run`
//! for synchronous ones), and a join is the batch of jobs created together
//! (`maybe_done_at`, back to back) or run by one `par_run`.
//!
//! An instance that ends early (an exit or a panic) does not run every statement and is not
//! compared: [`summary`] counts it. Regions are told apart by the context that runs them (a job,
//! or a thread outside any job). A task that moves to another thread after a region started
//! (`MultiExecutor`) fails closed: each statement it runs there is counted as untraceable and
//! logged, and its instance is never compared.
extern crate std;

use crate::__private::Site;
use alloc::{format, string::String, vec::Vec};
use core::cell::Cell;
use std::{collections::HashMap, sync::Mutex, thread::ThreadId};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Ctx {
    Host(ThreadId),
    Job(u64),
}

struct Instance {
    site: *const Site,
    plan: &'static str,
    wanted: usize,
    ran: Vec<(usize, Option<u64>)>,
    ctx: Ctx,
}

struct Job {
    instance: u64,
    join: u64,
}

#[derive(Default)]
struct State {
    next: u64,
    instances: HashMap<u64, Instance>,
    jobs: HashMap<u64, Job>,
    /// Per context, its open instances, innermost last.
    open: HashMap<Ctx, Vec<u64>>,
    /// Per context, the batch its last event created a job in, if that was its last event.
    creating: HashMap<Ctx, u64>,
    /// Joins one of whose jobs has run: a job created after that is in the next join.
    started: Vec<u64>,
    checked: usize,
    incomplete: usize,
    /// Statements that ran in a context with no instance of their region open: the task moved to
    /// another thread after its region started. Never compared.
    untraceable: usize,
    sites: Vec<usize>,
}

// SAFETY: the raw `Site` pointers are only compared, never dereferenced across threads.
unsafe impl Send for State {}

static STATE: Mutex<Option<State>> = Mutex::new(None);

std::thread_local! {
    static CURRENT: Cell<Option<u64>> = const { Cell::new(None) };
}

fn ctx() -> Ctx {
    CURRENT
        .with(Cell::get)
        .map_or_else(|| Ctx::Host(std::thread::current().id()), Ctx::Job)
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(|p| p.into_inner());
    f(guard.get_or_insert_with(State::default))
}

impl State {
    fn fresh(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn top(&self, ctx: Ctx) -> Option<u64> {
        self.open.get(&ctx).and_then(|s| s.last().copied())
    }
}

/// A region starts here.
pub(crate) fn begin(site: &'static Site) {
    let ctx = ctx();
    with(|s| {
        s.creating.remove(&ctx);
        // An earlier instance of this region in this context that did not finish ended early.
        let stale: Vec<u64> = s
            .open
            .get(&ctx)
            .into_iter()
            .flatten()
            .copied()
            .filter(|i| {
                s.instances
                    .get(i)
                    .is_some_and(|x| core::ptr::eq(x.site, site))
            })
            .collect();
        for i in stale {
            s.instances.remove(&i);
            s.incomplete += 1;
            log("ended early", site);
        }
        if let Some(stack) = s.open.get_mut(&ctx) {
            stack.retain(|i| s.instances.contains_key(i));
        }
        let id = s.fresh();
        let wanted = site
            .0
            .split(" gates ")
            .next()
            .unwrap_or("")
            .split([';', '|', ','])
            .filter(|p| !p.trim().is_empty())
            .count();
        s.instances.insert(
            id,
            Instance {
                site,
                plan: site.0,
                wanted,
                ran: Vec::new(),
                ctx,
            },
        );
        s.open.entry(ctx).or_default().push(id);
    });
}

/// An async job is created: its key, in the batch of jobs created with it.
pub(crate) fn create() -> u64 {
    let ctx = ctx();
    with(|s| {
        let Some(instance) = s.top(ctx) else {
            return 0;
        };
        let join = match s.creating.get(&ctx) {
            Some(&j) if !s.started.contains(&j) => j,
            _ => s.fresh(),
        };
        s.creating.insert(ctx, join);
        let key = s.fresh();
        s.jobs.insert(key, Job { instance, join });
        key
    })
}

/// `par_run` runs `n` jobs together: their keys.
pub(crate) fn batch(n: usize) -> Vec<u64> {
    let ctx = ctx();
    with(|s| {
        s.creating.remove(&ctx);
        let Some(instance) = s.top(ctx) else {
            return alloc::vec![0; n];
        };
        let join = s.fresh();
        (0..n)
            .map(|_| {
                let key = s.fresh();
                s.jobs.insert(key, Job { instance, join });
                key
            })
            .collect()
    })
}

/// Runs `f` as job `key`.
pub(crate) fn enter<R>(key: u64, f: impl FnOnce() -> R) -> R {
    if key == 0 {
        return f();
    }
    // Its join has started: no later job joins it.
    with(|s| {
        if let Some(join) = s.jobs.get(&key).map(|j| j.join)
            && !s.started.contains(&join)
        {
            s.started.push(join);
        }
    });
    struct Restore(Option<u64>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.with(|c| c.set(self.0));
        }
    }
    let _restore = Restore(CURRENT.with(|c| c.replace(Some(key))));
    f()
}

/// Statement `pos` of the region at `site` runs now.
pub(crate) fn stmt(site: &'static Site, pos: usize) {
    let ctx = ctx();
    let failed = with(|s| {
        s.creating.remove(&ctx);
        let by_job = match ctx {
            Ctx::Job(j) => s
                .jobs
                .get(&j)
                .filter(|job| {
                    s.instances
                        .get(&job.instance)
                        .is_some_and(|i| core::ptr::eq(i.site, site))
                })
                .map(|job| (job.instance, Some(j))),
            Ctx::Host(_) => None,
        };
        let found = by_job.or_else(|| {
            s.open
                .get(&ctx)?
                .iter()
                .rev()
                .copied()
                .find(|i| {
                    s.instances
                        .get(i)
                        .is_some_and(|x| core::ptr::eq(x.site, site))
                })
                .map(|i| (i, None))
        });
        let Some((id, job)) = found else {
            // The region began in this task, but not in this context: the task resumed on
            // another thread. What it runs here cannot be told apart from another task's, so it
            // is reported, not compared (the instance it belongs to never completes).
            s.untraceable += 1;
            log("untraceable here", site);
            return None;
        };
        let instance = s.instances.get_mut(&id)?;
        instance.ran.push((pos, job));
        if instance.ran.len() < instance.wanted {
            return None;
        }
        let instance = s.instances.remove(&id)?;
        if let Some(stack) = s.open.get_mut(&instance.ctx) {
            stack.retain(|i| *i != id);
        }
        s.checked += 1;
        let key = site as *const Site as usize;
        if !s.sites.contains(&key) {
            s.sites.push(key);
        }
        let run = steps(&instance.ran, &s.jobs);
        let plan = parse(instance.plan);
        log(if run == plan { "same" } else { "differs" }, site);
        (run != plan).then(|| {
            format!(
                "psync: the run is not the plan (P5): it ran {} but the plan is {}",
                show(&run),
                show(&plan)
            )
        })
    });
    if let Some(why) = failed {
        panic!("{why}");
    }
}

/// With `PSYNC_TRACE_LOG=<file>`, one line per instance (`same`, `differs`, `ended early`) or per
/// statement `untraceable here`, then the function's `file:line:name`, and the plan.
fn log(what: &str, site: &Site) {
    use std::io::Write;
    let Some(path) = std::env::var_os("PSYNC_TRACE_LOG") else {
        return;
    };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{what}\t{}:{}:{}\t{}", site.1, site.2, site.3, site.0);
    }
}

/// What the trace saw so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    /// Instances compared with their plan (each equal: one that differs panics).
    pub checked: usize,
    /// Instances that ended early, by an exit or a panic, and were not compared.
    pub incomplete: usize,
    /// Distinct regions compared.
    pub regions: usize,
    /// Statements that ran after their task moved to another thread: not compared, and a run
    /// with any is not a test of plan = run (`scripts/plan-run.sh` fails on them).
    pub untraceable: usize,
}

/// What the trace saw so far.
pub fn summary() -> Summary {
    with(|s| Summary {
        checked: s.checked,
        incomplete: s.incomplete,
        regions: s.sites.len(),
        untraceable: s.untraceable,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Seq(Vec<usize>),
    Join(Vec<Vec<usize>>),
}

fn normalize(steps: Vec<Step>) -> Vec<Step> {
    let mut out: Vec<Step> = Vec::new();
    for step in steps {
        let step = match step {
            Step::Join(mut chains) if chains.len() > 1 => {
                chains.sort();
                Step::Join(chains)
            }
            Step::Join(chains) => Step::Seq(chains.into_iter().flatten().collect()),
            seq => seq,
        };
        match (out.last_mut(), step) {
            (Some(Step::Seq(a)), Step::Seq(b)) => a.extend(b),
            (_, step) => out.push(step),
        }
    }
    out
}

/// The run's steps: a statement outside every job on its own; each join as its jobs' statements.
fn steps(ran: &[(usize, Option<u64>)], jobs: &HashMap<u64, Job>) -> Vec<Step> {
    let mut out: Vec<Step> = Vec::new();
    // Per join: its step's index, and its jobs in the order they first ran.
    let mut joins: HashMap<u64, (usize, Vec<u64>)> = HashMap::new();
    let mut chains: HashMap<u64, Vec<usize>> = HashMap::new();
    for &(pos, job) in ran {
        let Some(job) = job else {
            out.push(Step::Seq(alloc::vec![pos]));
            continue;
        };
        let join = jobs.get(&job).map_or(0, |j| j.join);
        match joins.get_mut(&join) {
            Some((_, members)) => {
                if !members.contains(&job) {
                    members.push(job);
                }
            }
            None => {
                // The join's place among the steps: where its first statement ran.
                out.push(Step::Join(Vec::new()));
                joins.insert(join, (out.len() - 1, alloc::vec![job]));
            }
        }
        chains.entry(job).or_default().push(pos);
    }
    for (index, members) in joins.values() {
        out[*index] = Step::Join(members.iter().map(|m| chains[m].clone()).collect());
    }
    normalize(out)
}

/// The plan's steps: `levels;…`, each `chain|…`, each `pos,…`, then ` gates …`.
fn parse(plan: &str) -> Vec<Step> {
    let levels = plan.split(" gates ").next().unwrap_or("");
    normalize(
        levels
            .split(';')
            .filter(|l| !l.is_empty())
            .map(|level| {
                Step::Join(
                    level
                        .split('|')
                        .map(|c| c.split(',').filter_map(|p| p.trim().parse().ok()).collect())
                        .collect(),
                )
            })
            .collect(),
    )
}

fn show(steps: &[Step]) -> String {
    let chain = |c: &Vec<usize>| {
        c.iter()
            .map(|p| format!("{p}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    steps
        .iter()
        .map(|s| match s {
            Step::Seq(c) => c
                .iter()
                .map(|p| format!("{p}"))
                .collect::<Vec<_>>()
                .join(";"),
            Step::Join(cs) => cs.iter().map(chain).collect::<Vec<_>>().join("|"),
        })
        .collect::<Vec<_>>()
        .join(";")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_parse_to_normal_form() {
        assert_eq!(
            parse("0|1;2;3 gates "),
            alloc::vec![
                Step::Join(alloc::vec![alloc::vec![0], alloc::vec![1]]),
                Step::Seq(alloc::vec![2, 3])
            ]
        );
        assert_eq!(parse("1|0 gates 1<0:1"), parse("0|1 gates "));
    }
}
