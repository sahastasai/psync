//! Translation validation of the schedule (GOALS §2, P5): the schedule the compiled code runs,
//! recovered from its MIR, must be the plan the macro printed its certificate from.
//!
//! The macro embeds the plan it used (`const __PSYNC_PLAN_<region>: &str`) and names every
//! statement of a changed region with `stmt_at::<REGION, POS>()`. Nothing else the macro writes
//! is believed: which join a job belongs to, the order of joins and statements, and which
//! statements a job runs all come from where the code is.
//! - **Order** is dominance in the control-flow graph. In a coroutine, an await is a return
//!   that sets the state, and the entry block jumps to every resume point. So the entry
//!   switch's resume edges are replaced by edges from each suspend point to its resume block,
//!   and program order is dominance in that graph. Events of a region that are not totally
//!   ordered by it are not straight-line code: a mismatch.
//! - **A job's join** is the `poll_fn` (async) or `par_run` (synchronous) call its value flows
//!   into, through assignments, borrows, casts and aggregates, never through a call. Each job
//!   must reach exactly one join, and its creation must come before it.
//! - **A job's statements** are the `stmt_at` calls in its own body, in that body's order.
//!
//! Premise left, stated in the certificate: inside a statement that branches, the `stmt_at`
//! calls of a nested region are ordered by first occurrence. A region's own markers stand
//! before whole statements, so they never branch.
use rustc_hir::def::DefKind;
use rustc_hir::def_id::{DefId, LocalDefId};
use rustc_middle::mir::{BasicBlock, Body, Operand, Place, Rvalue, StatementKind, TerminatorKind};
use rustc_middle::ty::{self, TyCtxt};
use std::collections::{BTreeMap, HashMap, HashSet};

/// One step of a region's run: statements in sequence, or a join of chains.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Seq(Vec<usize>),
    /// The chains, each its statements in order; sorted, since a join has no order.
    Join(Vec<Vec<usize>>),
}

/// Sequential steps merge, and a join of one chain is a sequence.
fn normalize(steps: Vec<Step>) -> Vec<Step> {
    let mut out: Vec<Step> = Vec::new();
    for step in steps {
        let step = match step {
            Step::Join(chains) if chains.len() == 1 => Step::Seq(chains[0].clone()),
            Step::Join(mut chains) => {
                chains.sort();
                Step::Join(chains)
            }
            seq => seq,
        };
        match (out.last_mut(), step) {
            (Some(Step::Seq(prev)), Step::Seq(next)) => prev.extend(next),
            (_, step) => out.push(step),
        }
    }
    out
}

/// The plan as the macro embedded it: levels by `;`, chains by `|`, statements by `,`; gates
/// after ` gates ` as `waits<on:pairs`.
pub fn parse_plan(text: &str) -> Option<(Vec<Step>, Vec<(usize, usize, usize)>)> {
    let (levels, gates) = text.split_once(" gates ")?;
    let steps = levels
        .split(';')
        .map(|level| {
            let chains = level
                .split('|')
                .map(|c| {
                    c.split(',')
                        .map(|p| p.parse().ok())
                        .collect::<Option<Vec<usize>>>()
                })
                .collect::<Option<Vec<_>>>()?;
            Some(if chains.len() == 1 {
                Step::Seq(chains.into_iter().next().unwrap())
            } else {
                Step::Join(chains)
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let gates = gates
        .split(',')
        .filter(|g| !g.is_empty())
        .map(|g| {
            let (waits, rest) = g.split_once('<')?;
            let (on, pairs) = rest.split_once(':')?;
            Some((waits.parse().ok()?, on.parse().ok()?, pairs.parse().ok()?))
        })
        .collect::<Option<Vec<_>>>()?;
    Some((normalize(steps), gates))
}

/// A region's plan and the function it is in.
pub struct Planned {
    pub function: DefId,
    pub region: usize,
    pub steps: Vec<Step>,
    pub gates: Vec<(usize, usize, usize)>,
}

/// Every `__PSYNC_PLAN_<region>` constant of the crate.
pub fn plans(tcx: TyCtxt<'_>) -> Vec<Planned> {
    let mut out = Vec::new();
    for owner in tcx.hir_body_owners() {
        if tcx.def_kind(owner) != DefKind::Const {
            continue;
        }
        let Some(name) = tcx.opt_item_name(owner.to_def_id()) else {
            continue;
        };
        let Some(region) = name
            .as_str()
            .strip_prefix("__PSYNC_PLAN_")
            .and_then(|r| r.parse().ok())
        else {
            continue;
        };
        let rustc_hir::ExprKind::Lit(lit) = tcx.hir_body_owned_by(owner).value.kind else {
            continue;
        };
        let rustc_ast::LitKind::Str(text, _) = lit.node else {
            continue;
        };
        // A constant is its own typeck root: the function is its parent's.
        let function = tcx.typeck_root_def_id(tcx.parent(owner.to_def_id()));
        match parse_plan(text.as_str()) {
            Some((steps, gates)) => out.push(Planned {
                function,
                region,
                steps,
                gates,
            }),
            None => out.push(Planned {
                function,
                region,
                steps: Vec::new(),
                gates: Vec::new(),
            }),
        }
    }
    out
}

/// What one body's calls say, for validation.
#[derive(Default)]
struct Calls<'tcx> {
    /// `stmt_at::<REGION, POS>()`: (block, region, position).
    stmts: Vec<(BasicBlock, usize, usize)>,
    /// `maybe_done_at` / `job_at`: (block, where its value goes, the job's body).
    jobs: Vec<(BasicBlock, Place<'tcx>, DefId)>,
    /// `poll_fn` / `par_run`: (block, the places its arguments read).
    joins: Vec<(BasicBlock, Vec<Place<'tcx>>)>,
}

fn calls<'tcx>(tcx: TyCtxt<'tcx>, body: &Body<'tcx>) -> Calls<'tcx> {
    let mut out = Calls::default();
    for (bb, data) in body.basic_blocks.iter_enumerated() {
        let TerminatorKind::Call {
            func,
            args,
            destination,
            ..
        } = &data.terminator().kind
        else {
            continue;
        };
        let Some((callee, gargs)) = func.const_fn_def() else {
            continue;
        };
        let krate = tcx.crate_name(callee.krate);
        let name = tcx.item_name(callee);
        let usize_at = |i: usize| match gargs.const_at(i).kind() {
            ty::ConstKind::Value(v) => v.try_to_target_usize(tcx),
            _ => None,
        };
        let places = || {
            args.iter()
                .filter_map(|a| match &a.node {
                    Operand::Copy(p) | Operand::Move(p) => Some(*p),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        match (krate.as_str(), name.as_str()) {
            ("psync", "stmt_at") => {
                if let (Some(r), Some(p)) = (usize_at(0), usize_at(1)) {
                    out.stmts.push((bb, r as usize, p as usize));
                }
            }
            ("psync", "maybe_done_at" | "job_at") => {
                if let Some(job) = super::coroutine_of(gargs.type_at(7)) {
                    out.jobs.push((bb, *destination, job));
                }
            }
            ("psync", "par_run") | ("core" | "std", "poll_fn") => {
                out.joins.push((bb, places()));
            }
            _ => {}
        }
    }
    out
}

/// Program order of a body's blocks: `before(a, b)` when every path to `b` passes `a`, in the
/// graph with a coroutine's suspend points joined to their resume blocks.
struct Order {
    dom: Vec<Vec<bool>>,
}

impl Order {
    fn new(tcx: TyCtxt<'_>, def_id: DefId, body: &Body<'_>) -> Self {
        let n = body.basic_blocks.len();
        let mut succ: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (bb, data) in body.basic_blocks.iter_enumerated() {
            for s in data.terminator().successors() {
                if !body.basic_blocks[s].is_cleanup {
                    succ[bb.as_usize()].push(s.as_usize());
                }
            }
        }
        if tcx.is_coroutine(def_id) {
            // The entry switch on the state: keep only the first run (state 0).
            let entry = &body.basic_blocks[BasicBlock::from_usize(0)];
            let mut resume: HashMap<u128, usize> = HashMap::new();
            if let TerminatorKind::SwitchInt { targets, .. } = &entry.terminator().kind {
                for (value, target) in targets.iter() {
                    resume.insert(value, target.as_usize());
                }
                succ[0] = resume.get(&0).copied().into_iter().collect();
            }
            // A suspend point sets the state and returns; it continues at the state's resume
            // block.
            for (bb, data) in body.basic_blocks.iter_enumerated() {
                if !matches!(data.terminator().kind, TerminatorKind::Return) {
                    continue;
                }
                for s in &data.statements {
                    if let StatementKind::SetDiscriminant { variant_index, .. } = &s.kind {
                        let v = variant_index.as_usize() as u128;
                        if v >= 3
                            && let Some(&target) = resume.get(&v)
                        {
                            succ[bb.as_usize()].push(target);
                        }
                    }
                }
            }
        }
        // Dominators, by iteration to a fixed point.
        let mut pred: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (a, ss) in succ.iter().enumerate() {
            for &b in ss {
                pred[b].push(a);
            }
        }
        let mut dom = vec![vec![true; n]; n];
        dom[0] = vec![false; n];
        dom[0][0] = true;
        let mut changed = true;
        while changed {
            changed = false;
            for b in 1..n {
                let mut next = vec![true; n];
                let mut any = false;
                for &p in &pred[b] {
                    any = true;
                    for (x, d) in next.iter_mut().enumerate() {
                        *d &= dom[p][x];
                    }
                }
                if !any {
                    next = vec![false; n];
                }
                next[b] = true;
                if next != dom[b] {
                    dom[b] = next;
                    changed = true;
                }
            }
        }
        Order { dom }
    }

    /// `a` runs before `b` on every path to `b`.
    fn before(&self, a: BasicBlock, b: BasicBlock) -> bool {
        a != b && self.dom[b.as_usize()][a.as_usize()]
    }

    /// The blocks in program order, if they are totally ordered.
    fn sort(&self, blocks: &[BasicBlock]) -> Option<Vec<BasicBlock>> {
        let mut sorted = blocks.to_vec();
        sorted.sort_by_key(|b| self.dom[b.as_usize()].iter().filter(|d| **d).count());
        sorted
            .windows(2)
            .all(|w| self.before(w[0], w[1]))
            .then_some(sorted)
    }
}

/// `read` is `tracked` or a part of it.
fn within<'tcx>(tracked: &Place<'tcx>, read: &Place<'tcx>) -> bool {
    tracked.local == read.local
        && read.projection.len() >= tracked.projection.len()
        && read.projection[..tracked.projection.len()] == tracked.projection[..]
}

/// Everything `start` flows into within `body`, through statements (never calls).
fn flows<'tcx>(body: &Body<'tcx>, start: Place<'tcx>) -> Vec<Place<'tcx>> {
    let mut tracked = vec![start];
    let mut changed = true;
    while changed {
        changed = false;
        for data in body.basic_blocks.iter() {
            for s in &data.statements {
                let StatementKind::Assign(assign) = &s.kind else {
                    continue;
                };
                let (lhs, rvalue) = &**assign;
                let mut reads: Vec<Place<'tcx>> = Vec::new();
                let operand = |o: &Operand<'tcx>, reads: &mut Vec<Place<'tcx>>| {
                    if let Operand::Copy(p) | Operand::Move(p) = o {
                        reads.push(*p);
                    }
                };
                match rvalue {
                    Rvalue::Use(o, _) | Rvalue::Cast(_, o, _) | Rvalue::Repeat(o, _) => {
                        operand(o, &mut reads)
                    }
                    Rvalue::Ref(_, _, p) | Rvalue::RawPtr(_, p) => reads.push(*p),
                    Rvalue::Aggregate(_, ops) => ops.iter().for_each(|o| operand(o, &mut reads)),
                    _ => {}
                }
                if reads.iter().any(|r| tracked.iter().any(|t| within(t, r)))
                    && !tracked.contains(lhs)
                {
                    tracked.push(*lhs);
                    changed = true;
                }
            }
        }
    }
    tracked
}

/// A region whose compiled schedule is not its plan, or could not be recovered.
pub struct Mismatch {
    pub function: DefId,
    pub region: usize,
    pub why: String,
}

/// Recover every planned region's schedule and compare it with its plan.
pub fn validate<'tcx>(tcx: TyCtxt<'tcx>, planned: &[Planned]) -> (usize, Vec<Mismatch>) {
    let mut functions: Vec<DefId> = Vec::new();
    for p in planned {
        if !functions.contains(&p.function) {
            functions.push(p.function);
        }
    }
    let mut matched = 0;
    let mut mismatches = Vec::new();
    for function in functions {
        // The function and every closure and async block in it.
        let bodies: Vec<DefId> = tcx
            .hir_body_owners()
            .map(LocalDefId::to_def_id)
            .filter(|d| tcx.typeck_root_def_id(*d) == function && tcx.is_mir_available(*d))
            .filter(|d| !matches!(tcx.def_kind(*d), DefKind::Const))
            .collect();
        let found: HashMap<DefId, Calls<'tcx>> = bodies
            .iter()
            .map(|&d| (d, calls(tcx, tcx.optimized_mir(d))))
            .collect();
        for plan in planned.iter().filter(|p| p.function == function) {
            let r = plan.region;
            let fail = |why: String| Mismatch {
                function,
                region: r,
                why,
            };
            if plan.steps.is_empty() {
                mismatches.push(fail("its embedded plan does not parse".into()));
                continue;
            }
            match recover(tcx, r, &found) {
                Ok(steps) if steps == plan.steps => matched += 1,
                Ok(steps) => mismatches.push(fail(format!(
                    "the compiled code runs {} but the plan is {}",
                    show(&steps),
                    show(&plan.steps)
                ))),
                Err(why) => mismatches.push(fail(why)),
            }
        }
    }
    (matched, mismatches)
}

/// The steps as the plan writes them.
pub fn show(steps: &[Step]) -> String {
    let chain = |c: &Vec<usize>| c.iter().map(usize::to_string).collect::<Vec<_>>().join(",");
    steps
        .iter()
        .map(|s| match s {
            Step::Seq(c) => chain(c),
            Step::Join(cs) => cs.iter().map(chain).collect::<Vec<_>>().join("|"),
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn recover<'tcx>(
    tcx: TyCtxt<'tcx>,
    r: usize,
    found: &HashMap<DefId, Calls<'tcx>>,
) -> Result<Vec<Step>, String> {
    // A job of the region: a job whose own body names the region's statements.
    let job_stmts = |job: DefId| -> Result<Vec<usize>, String> {
        let calls = found
            .get(&job)
            .ok_or_else(|| format!("the body of job {job:?} is not available"))?;
        let marks: Vec<(BasicBlock, usize)> = calls
            .stmts
            .iter()
            .filter(|(_, region, _)| *region == r)
            .map(|(bb, _, p)| (*bb, *p))
            .collect();
        let order = Order::new(tcx, job, tcx.optimized_mir(job));
        let blocks: Vec<BasicBlock> = marks.iter().map(|(b, _)| *b).collect();
        let sorted = order
            .sort(&blocks)
            .ok_or("a job's statements are not straight-line code")?;
        Ok(sorted
            .iter()
            .map(|b| marks.iter().find(|(x, _)| x == b).unwrap().1)
            .collect())
    };
    let is_region_job = |job: DefId| {
        found
            .get(&job)
            .is_some_and(|c| c.stmts.iter().any(|(_, region, _)| *region == r))
    };
    let job_bodies: HashSet<DefId> = found
        .values()
        .flat_map(|c| c.jobs.iter().map(|(_, _, j)| *j))
        .filter(|j| is_region_job(*j))
        .collect();
    // The host: the one body that creates the region's jobs and runs its other statements.
    let hosts: Vec<DefId> = found
        .iter()
        .filter(|(body, calls)| {
            calls.jobs.iter().any(|(_, _, j)| job_bodies.contains(j))
                || !job_bodies.contains(body)
                    && calls.stmts.iter().any(|(_, region, _)| *region == r)
        })
        .map(|(body, _)| *body)
        .collect();
    let host = match hosts.iter().collect::<Vec<_>>()[..] {
        [host] => *host,
        [] => return Err("none of its statements is in the compiled code".into()),
        _ => return Err("its statements are spread over several bodies".into()),
    };
    let calls = &found[&host];
    let body = tcx.optimized_mir(host);
    let order = Order::new(tcx, host, body);
    // Each job's join: where its value flows.
    let mut join_of: BTreeMap<BasicBlock, Vec<(BasicBlock, DefId)>> = BTreeMap::new();
    for (bb, dest, job) in calls.jobs.iter().filter(|(_, _, j)| job_bodies.contains(j)) {
        let tracked = flows(body, *dest);
        let joins: Vec<BasicBlock> = calls
            .joins
            .iter()
            .filter(|(_, args)| args.iter().any(|a| tracked.iter().any(|t| within(t, a))))
            .map(|(j, _)| *j)
            .collect();
        let [join] = joins[..] else {
            return Err(format!("a job reaches {} joins, not one", joins.len()));
        };
        if !order.before(*bb, join) {
            return Err("a job is created after the join that runs it".into());
        }
        join_of.entry(join).or_default().push((*bb, *job));
    }
    // The region's events in the host, in program order.
    let mut events: Vec<(BasicBlock, Option<usize>)> = calls
        .stmts
        .iter()
        .filter(|(_, region, _)| *region == r)
        .map(|(bb, _, p)| (*bb, Some(*p)))
        .collect();
    events.extend(join_of.keys().map(|j| (*j, None)));
    let blocks: Vec<BasicBlock> = events.iter().map(|(b, _)| *b).collect();
    let sorted = order
        .sort(&blocks)
        .ok_or("its statements and joins are not straight-line code")?;
    let mut steps = Vec::new();
    for bb in sorted {
        match events.iter().find(|(b, _)| *b == bb).unwrap().1 {
            Some(p) => steps.push(Step::Seq(vec![p])),
            None => {
                let chains = join_of[&bb]
                    .iter()
                    .map(|(_, job)| job_stmts(*job))
                    .collect::<Result<Vec<_>, _>>()?;
                steps.push(Step::Join(chains));
            }
        }
    }
    let steps = normalize(steps);
    // Every statement exactly once.
    let mut seen: Vec<usize> = steps
        .iter()
        .flat_map(|s| match s {
            Step::Seq(c) => c.clone(),
            Step::Join(cs) => cs.concat(),
        })
        .collect();
    let n = seen.len();
    seen.sort();
    seen.dedup();
    if seen.len() != n {
        return Err("a statement runs more than once".into());
    }
    Ok(steps)
}
