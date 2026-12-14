//! `cargo psync check`: verifies `#[psync::graph]` rewrites against the compiled bodies of callees.
//!
//! `#[psync::graph]` sees only the tokens of the function it rewrites. It judges every call by its
//! name: `api.get(..)` reads, `store.put(..)` writes, `do_work(x)` is unknown. `cargo psync check`
//! runs the compiler with a custom driver (`psync-driver`, like `clippy-driver`) that sees the
//! program after type checking, as MIR:
//!
//! 1. **Summaries.** For every function of every crate in the build, the driver computes which
//!    effects on the outside world the function performs: file reads and writes (`std::fs`,
//!    `tokio::fs`, ...), sockets, processes, environment variables, and calls into other crates'
//!    APIs, classified by their verbs (`delete`, `list`, ...). Calls are resolved exactly (trait
//!    methods to their impls), callees in the same crate are followed into their bodies, and
//!    summaries of dependencies are read from files the driver wrote when it compiled them.
//! 2. **Checks.** In every function `#[psync::graph]` rewrote, the generated code marks each
//!    concurrent level and each prefetched loop (`maybe_done_at`, `over_at`) with what the macro
//!    assumed. The driver compares those assumptions with the summaries and warns where the
//!    rewrite runs two conflicting effects at once, performs a write before an earlier exit, or
//!    shares interior-mutable state between concurrent chains.
//!
//! This library holds the parts shared by the driver and the `cargo psync` front end: the effect
//! model, summary files and findings. It does not link the compiler.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub mod via;
pub use via::Via;

/// Where an effect lands.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Domain {
    /// The file system.
    Fs,
    /// Sockets used directly (`std::net`, `tokio::net`).
    Net,
    /// Environment variables and the working directory.
    Env,
    /// A child process: it may touch anything.
    Process,
    /// Standard output and error: the order of writes is visible.
    Output,
    /// Another crate's API, named by the type or module it belongs to (`kube::Api::<K>`).
    Service(String),
    /// Hidden state in the program's own memory, changed through a shared reference or a global:
    /// a `static` or `thread_local!` of a workspace crate, by path (`graph::PEAK`), or, when
    /// empty, the state behind a reference: the summarized function's parameter `arg`, or, without
    /// `arg`, a reference the driver could not follow (any state at all).
    State(String),
    /// A `static` or `thread_local!` marked `#[psync::observed]`: state the program measures on
    /// purpose (counters, logs of the schedule, the examples' timer). Listed in facts and
    /// certificates, never a conflict.
    Observed(String),
    /// A `thread_local!` key reached through `LocalKey`, in any crate but the standard library's
    /// (a `tracing` span, a per-thread RNG or cache), by path. On another thread the call sees
    /// another copy, so it tells where a synchronous job may run, not in what order: never a
    /// conflict; the facts carry it as `thread:`. The state itself, for a workspace key, is a
    /// separate [`Domain::State`] effect. A key marked `#[psync::observed]` has none.
    Thread(String),
}

/// How an effect touches its domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Access {
    Read,
    Write,
    /// A write whose order relative to others on the same domain is visible (`send`, `append`).
    Ordered,
}

/// One effect of a function, with the calls through which it happens.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Effect {
    pub domain: Domain,
    pub access: Access,
    /// A constant target (a file path or key), when the call's argument is a string literal.
    pub target: Option<String>,
    /// Without a constant target: the target is the value of this parameter of the summarized
    /// function (`fs::write(path, ..)` in `fn save(path: &Path, ..)` writes parameter 0). A caller
    /// replaces it by what it passes there (its own parameter, a constant, or anything).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arg: Option<usize>,
    /// The call chain from the summarized function to the operation, outermost first.
    pub via: Via,
    /// The target is exactly what the outermost call passes (a constant or a parameter), not a
    /// path the callee names itself: the macro's run-time gate compares such a path, which it
    /// keys on the call's argument (`psync-graph`'s `Visit::fact` sets the effect's `source` to
    /// it). Set where a call substitutes its argument ([`Self::arg`]), cleared at every call
    /// above that does not.
    ///
    /// "Exactly": `arg` is set only where the operation's path is the parameter's own value,
    /// through the conversions in `SAME_VALUE` (`as_ref`, `deref`, `to_path_buf`, ..). A helper
    /// that writes `p.join("x")` has no `arg` (its target is any file), so it is never `passed`:
    /// comparing two `p`s would decide `p/x` only if `x` is relative and has no `..`, which the
    /// summary does not record.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub passed: bool,
}

impl Effect {
    pub fn writes(&self) -> bool {
        self.access != Access::Read
    }

    /// `write file "cfg.toml"` / `read kube::Api::<K>`.
    pub fn describe(&self) -> String {
        let access = match self.access {
            Access::Read => "read",
            Access::Write => "write",
            Access::Ordered => "ordered write",
        };
        let domain = match &self.domain {
            Domain::Fs => "file".to_string(),
            Domain::Net => "socket".to_string(),
            Domain::Env => "environment".to_string(),
            Domain::Process => "process".to_string(),
            Domain::Output => "standard output".to_string(),
            Domain::Service(s) => format!("`{s}`"),
            Domain::State(s) if !s.is_empty() => format!("state `{s}`"),
            Domain::State(_) => match self.arg {
                Some(j) => format!("state behind parameter {j}"),
                None => "state behind a reference".to_string(),
            },
            Domain::Observed(s) => format!("observed state `{s}`"),
            Domain::Thread(s) => format!("thread-local `{s}`"),
        };
        match &self.target {
            Some(t) => format!("{access} {domain} {t:?}"),
            None => format!("{access} {domain}"),
        }
    }

    /// `helper -> std::fs::write`.
    pub fn path(&self) -> String {
        self.via.join(" -> ")
    }
}

/// Whether two effects may not run concurrently: one writes, they may reach the same resource,
/// and their targets may be the same (or both are ordered writes on one domain).
pub fn conflict(a: &Effect, b: &Effect) -> bool {
    if !(a.writes() || b.writes()) {
        return false;
    }
    let same_domain = match (&a.domain, &b.domain) {
        // Observed state is measured on purpose: never a conflict.
        (Domain::Observed(_), _) | (_, Domain::Observed(_)) => return false,
        // Which thread a call runs on, not an order: the checker places it (`check_level`).
        (Domain::Thread(_), _) | (_, Domain::Thread(_)) => return false,
        // State behind an unknown reference may be any state; a static is only itself.
        (Domain::State(x), Domain::State(y)) => return x.is_empty() || y.is_empty() || x == y,
        // A child process cannot touch this process's memory.
        (Domain::State(_), _) | (_, Domain::State(_)) => return false,
        // A child process cannot change this process's environment, but may touch anything else.
        (Domain::Process, Domain::Env) | (Domain::Env, Domain::Process) => {
            return a.domain == Domain::Env && a.writes() || b.domain == Domain::Env && b.writes();
        }
        (Domain::Process, _) | (_, Domain::Process) => return true,
        (x, y) => x == y,
    };
    if !same_domain {
        return false;
    }
    if a.access == Access::Ordered && b.access == Access::Ordered {
        return true;
    }
    match (&a.target, &b.target) {
        (Some(x), Some(y)) if a.domain == Domain::Fs => paths_overlap(x, y),
        (Some(x), Some(y)) => x == y,
        _ => true,
    }
}

/// Two file effects, one writing, whose paths differ as spellings: they may still name one file
/// (a hard link, a symlink, `..`, a bind mount), which no static check can rule out. A conflict
/// unless the project declares `files = "distinct"` in `psync.toml`.
pub fn files_may_alias(a: &Effect, b: &Effect) -> bool {
    (a.writes() || b.writes())
        && a.domain == Domain::Fs
        && b.domain == Domain::Fs
        && matches!((&a.target, &b.target), (Some(x), Some(y)) if !paths_overlap(x, y))
}

/// Equal paths, or one is a directory containing the other.
pub fn paths_overlap(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim_end_matches('/'), b.trim_end_matches('/'));
    a == b
        || b.strip_prefix(a).is_some_and(|r| r.starts_with('/'))
        || a.strip_prefix(b).is_some_and(|r| r.starts_with('/'))
}

/// The summary of one function, as stored for other crates.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FnSummary {
    /// The function's path, for people.
    pub path: String,
    pub effects: Vec<Effect>,
    /// Calls the driver could not see through (function pointers, `dyn` methods without a
    /// verb, other crates' functions without a summary).
    pub opaque: Vec<String>,
    /// It may panic explicitly (`unwrap`, `expect`, `panic!`, `assert!`) in the user's code,
    /// directly or through the user's own functions.
    #[serde(default)]
    pub panics: bool,
    /// Trait methods it calls through `dyn` or an unresolved generic, by key: their effects
    /// are the union over every implementation in the build, resolved by [`link`].
    #[serde(default)]
    pub deferred: Vec<String>,
}

/// What one call in a `#[psync::graph]` function does, for the macro.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CallFact {
    /// The callee's path, as resolved by the compiler.
    pub callee: String,
    /// The callee's name as written at the call site, to detect stale facts.
    pub name: String,
    pub effects: Vec<Effect>,
    pub panics: bool,
    pub deferred: Vec<String>,
    /// Some of its callees could not be seen through.
    pub opaque: bool,
    /// The arguments whose memory the callee may write (0 is a method's receiver); `None`:
    /// unknown, so the macro keeps its token rule.
    #[serde(default)]
    pub writes_args: Option<Vec<usize>>,
}

/// Every summary of one crate, keyed by the stable hash of each function's definition path.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CrateSummaries {
    /// The file's chain table, written first so that the chains after it can name its nodes
    /// (see [`via`]); absent in files written before it.
    #[serde(default, skip_serializing_if = "via::TableMark::plain")]
    pub chains: via::TableMark,
    pub crate_name: String,
    /// The compiler's stable id of the crate: a function of a summarized crate that is missing
    /// from `functions` has no effects.
    #[serde(default)]
    pub crate_id: String,
    pub functions: BTreeMap<String, FnSummary>,
    /// Trait method key -> keys of this crate's methods implementing it.
    #[serde(default)]
    pub impls: BTreeMap<String, Vec<String>>,
    /// Call sites in `#[psync::graph]` functions, by `file:line:column` of the callee's name.
    #[serde(default)]
    pub calls: BTreeMap<String, CallFact>,
    /// Cargo marks the crate as a library (see the driver's `is_registry`): its summaries leave
    /// out internals, under the library-opacity premise.
    #[serde(default)]
    pub library: bool,
}

impl CrateSummaries {
    /// The summary file's text: each distinct call chain written once, in the table in front.
    pub fn to_json(&self) -> serde_json::Result<String> {
        let mut writer = via::Writer::default();
        for f in self.functions.values() {
            for e in &f.effects {
                writer.add(&e.via);
            }
        }
        for c in self.calls.values() {
            for e in &c.effects {
                writer.add(&e.via);
            }
        }
        via::writing(writer, || serde_json::to_string(self)).0
    }

    /// Read a summary file, with or without a chain table.
    pub fn from_json(text: &str) -> serde_json::Result<Self> {
        via::reading(|| serde_json::from_str(text))
    }
}

/// The effects of a deferred trait method: the union over its implementations in the build.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Resolved {
    pub effects: Vec<Effect>,
    pub panics: bool,
    /// Implementations found.
    pub impls: usize,
    /// Some implementation, or a trait method it reaches through `dyn` in turn, calls what could
    /// not be seen through (a function pointer, a trait with no implementation in the build): its
    /// effects are a lower bound, not the whole story.
    #[serde(default)]
    pub opaque: bool,
}

/// Link-time resolution of `dyn` and generic trait calls over the whole build (closed world):
/// every deferred trait method's effects are the union of its implementations' effects, and
/// of what those call through `dyn` in turn.
pub fn link(crates: &[CrateSummaries]) -> BTreeMap<String, Resolved> {
    let mut functions: BTreeMap<&str, &FnSummary> = BTreeMap::new();
    let mut impls: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    // Implementations in a library, by key: the library's name.
    let mut in_library: BTreeMap<&str, &str> = BTreeMap::new();
    for c in crates {
        for (k, f) in &c.functions {
            functions.insert(k, f);
        }
        for (t, is) in &c.impls {
            impls
                .entry(t)
                .or_default()
                .extend(is.iter().map(String::as_str));
            if c.library {
                for i in is {
                    in_library.insert(i, &c.crate_name);
                }
            }
        }
    }
    let mut out: BTreeMap<String, Resolved> = BTreeMap::new();
    let mut traits: Vec<&str> = impls.keys().copied().collect();
    for f in functions.values() {
        traits.extend(f.deferred.iter().map(String::as_str));
    }
    traits.sort();
    traits.dedup();
    for t in traits {
        let mut resolved = Resolved::default();
        let mut stack = vec![t];
        let mut seen = std::collections::BTreeSet::new();
        let root = t;
        while let Some(t) = stack.pop() {
            if !seen.insert(t) {
                continue;
            }
            // A trait reached from an implementation with none in the build: one may exist
            // outside it. (The root's case is `impls == 0`, which `resolve_call` reads.)
            if t != root && impls.get(t).is_none_or(|is| is.is_empty()) {
                resolved.opaque = true;
            }
            for i in impls.get(t).into_iter().flatten() {
                resolved.impls += 1;
                // Its summary leaves out the library's internals: the call rests on that.
                if let Some(krate) = in_library.get(i) {
                    let e = Effect {
                        domain: Domain::Service(format!("library:{krate}")),
                        access: Access::Read,
                        target: None,
                        via: Via::default(),
                        arg: None,
                        passed: false,
                    };
                    if !resolved.effects.iter().any(|x| same_effect(x, &e)) {
                        resolved.effects.push(e);
                    }
                }
                // An implementation without a summary has no effects (summaries omit those).
                let Some(f) = functions.get(i) else { continue };
                resolved.panics |= f.panics;
                resolved.opaque |= !f.opaque.is_empty();
                for e in &f.effects {
                    // A parameter of the implementation, not of the call site: unknown here.
                    let e = Effect {
                        arg: None,
                        ..e.clone()
                    };
                    if !resolved.effects.iter().any(|x| same_effect(x, &e)) {
                        resolved.effects.push(e);
                    }
                }
                stack.extend(f.deferred.iter().map(String::as_str));
            }
        }
        out.insert(t.to_string(), resolved);
    }
    out
}

fn same_effect(a: &Effect, b: &Effect) -> bool {
    a.domain == b.domain && a.access == b.access && a.target == b.target && a.arg == b.arg
}

/// The final effects of a call site: its own, and those of the trait methods it reaches
/// through `dyn`.
pub fn resolve_call(
    fact: &CallFact,
    linked: &BTreeMap<String, Resolved>,
) -> (Vec<Effect>, bool, bool) {
    let mut effects = fact.effects.clone();
    let mut panics = fact.panics;
    let mut opaque = fact.opaque;
    for t in &fact.deferred {
        // No implementation in the build: one may exist outside it.
        // An implementation that calls what could not be seen through: unknown too.
        opaque |= linked.get(t).is_none_or(|r| r.impls == 0 || r.opaque);
        if let Some(r) = linked.get(t) {
            panics |= r.panics;
            for e in &r.effects {
                let e = &Effect {
                    arg: None,
                    ..e.clone()
                };
                if !effects.iter().any(|x| same_effect(x, e)) {
                    let mut e = e.clone();
                    e.via.push_front(fact.callee.as_str());
                    effects.push(e);
                }
            }
        }
    }
    (effects, panics, opaque)
}

/// The facts file the macro reads (`PSYNC_FACTS`): one call site per line,
/// `site \t name \t panics \t opaque \t effects` (`opaque`: some callee could not be seen through), effects separated by `\x1e`, each
/// `domain \x1f access \x1f target`, then an optional sixth field `writes_args`: the
/// arguments the callee may write, comma-separated (empty: none; absent: unknown). Domains: `fs`, `net`, `env`, `process`, `output`,
/// `svc:<owner>`, `state:<static path>` (`state:` alone: the state behind the argument in the
/// fourth field, or, without one, any state), `observed:<static path>`, `thread:<key path>` (empty: a key of a library); accesses `r`, `w`, `o`. A line-based format keeps the macro free of a JSON
/// dependency. A `thread:` effect ([`Domain::Thread`]) orders nothing: it keeps a synchronous statement on
/// the calling thread.
pub fn facts_text(crates: &[CrateSummaries], linked: &BTreeMap<String, Resolved>) -> String {
    // One site can be compiled more than once (a crate built with two feature sets): merge the
    // facts conservatively.
    type Merged<'a> = (&'a CallFact, Vec<Effect>, bool, bool, Option<Vec<usize>>);
    let mut merged: BTreeMap<&str, Merged> = BTreeMap::new();
    for c in crates {
        for (site, fact) in &c.calls {
            let (effects, panics, opaque) = resolve_call(fact, linked);
            let entry = merged
                .entry(site)
                .or_insert_with(|| (fact, Vec::new(), false, false, fact.writes_args.clone()));
            // Union of what each build writes; unknown in any build is unknown.
            entry.4 = entry
                .4
                .take()
                .zip(fact.writes_args.as_ref())
                .map(|(mut a, b)| {
                    a.extend(b);
                    a.sort_unstable();
                    a.dedup();
                    a
                });
            for e in effects {
                if !entry.1.iter().any(|x| same_effect(x, &e)) {
                    entry.1.push(e);
                }
            }
            entry.2 |= panics;
            entry.3 |= opaque;
        }
    }
    let mut out = String::new();
    {
        for (site, (fact, effects, panics, opaque, writes_args)) in merged {
            let effects: Vec<String> = effects
                .iter()
                .map(|e| {
                    let domain = match &e.domain {
                        Domain::Thread(s) => format!("thread:{s}"),
                        Domain::Fs => "fs".to_string(),
                        Domain::Net => "net".to_string(),
                        Domain::Env => "env".to_string(),
                        Domain::Process => "process".to_string(),
                        Domain::Output => "output".to_string(),
                        Domain::Service(s) => format!("svc:{s}"),
                        Domain::State(s) => format!("state:{s}"),
                        Domain::Observed(s) => format!("observed:{s}"),
                    };
                    let access = match e.access {
                        Access::Read => "r",
                        Access::Write => "w",
                        Access::Ordered => "o",
                    };
                    // A fourth field: the target is the call's argument `j` (0 is the receiver of
                    // a method call).
                    let arg = e.arg.map(|j| format!("\x1f{j}")).unwrap_or_default();
                    format!(
                        "{domain}\x1f{access}\x1f{}{arg}",
                        e.target.as_deref().unwrap_or("")
                    )
                })
                .collect();
            let writes_args = writes_args
                .map(|a| {
                    let a: Vec<String> = a.iter().map(usize::to_string).collect();
                    format!("\t{}", a.join(","))
                })
                .unwrap_or_default();
            out += &format!(
                "{site}\t{}\t{}\t{}\t{}{writes_args}\n",
                fact.name,
                u8::from(panics),
                u8::from(opaque),
                effects.join("\x1e")
            );
        }
    }
    out
}

/// How serious a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    /// The rewrite changes what the program does to the outside world.
    Warning,
    /// The order of visible output, or of operations behind interior mutability, may change.
    Note,
}

/// One problem found in a rewritten function.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
    pub severity: Severity,
    /// `conflict`, `speculative-write`, `loop-speculative-write`, `loop-prefix-conflict`,
    /// `interior-mutability`, `output-order`, `cancellation`.
    pub kind: String,
    pub message: String,
    /// `file:line:column` of the primary location.
    pub location: String,
    /// The function the rewritten code is in.
    pub function: String,
    /// A machine-applicable fix: text to insert at a byte offset of a file (`cargo psync fix`).
    #[serde(default)]
    pub fix: Option<Fix>,
}

/// An insertion that fixes a finding: `#[psync::seq]` before the statement or loop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fix {
    pub file: String,
    pub offset: usize,
    pub insert: String,
}

/// The findings of one crate, as written by the driver.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CrateFindings {
    pub crate_name: String,
    pub checked_levels: usize,
    pub checked_loops: usize,
    /// Prefetched loops whose compiled code runs their plan (P5).
    pub validated_loops: usize,
    /// Per rewritten function: `(concurrent levels, prefetched loops)`.
    #[serde(default)]
    pub functions: BTreeMap<String, (usize, usize)>,
    /// Regions whose compiled schedule, recovered from MIR, is the plan the macro embedded
    /// (P5). A region where it is not is a `cert-mismatch` finding.
    #[serde(default)]
    pub validated_regions: usize,
    /// Each of those regions, for `psync-cert --validated`.
    #[serde(default)]
    pub validated: Vec<Validated>,
    pub findings: Vec<Finding>,
}

/// A region whose compiled schedule is its embedded plan.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Validated {
    /// The function's file, absolute.
    pub file: String,
    /// The function's name.
    pub function: String,
    /// The plan as the macro embedded it (`__PSYNC_PLAN_<region>`).
    pub plan: String,
    /// The macro planned with the compiler's facts (`check --facts`), not from the tokens alone
    /// as `cargo build` does.
    pub facts: bool,
}

/// `validated.tsv`: one validated region per line, `file<TAB>function<TAB>plan<TAB>tokens|facts`,
/// sorted. `psync-cert --validated` refuses to certify a region with no line.
pub fn validated_text(crates: &[CrateFindings]) -> String {
    let mut rows: Vec<&Validated> = crates.iter().flat_map(|c| &c.validated).collect();
    rows.sort();
    rows.dedup();
    rows.iter()
        .map(|v| {
            let how = if v.facts { "facts" } else { "tokens" };
            format!("{}\t{}\t{}\t{how}\n", v.file, v.function, v.plan)
        })
        .collect()
}

/// Read every `*.json` file in `dir` as `T`, skipping files that do not parse.
pub fn read_all<T: for<'de> Deserialize<'de>>(dir: &Path) -> Vec<T> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "json")
            && let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(value) = via::reading(|| serde_json::from_str(&text))
        {
            out.push(value);
        }
    }
    out
}

/// Environment variables the front end passes to the driver.
pub mod pdg;

pub mod env {
    /// Directory of per-crate summary files.
    pub const SUMMARIES: &str = "PSYNC_SUMMARY_DIR";
    /// Directory of per-crate findings files.
    pub const FINDINGS: &str = "PSYNC_FINDINGS_DIR";
    /// Set to `1` to make findings errors.
    pub const DENY: &str = "PSYNC_CHECK_DENY";
    /// Set to `1` to also report notes (output order, interior mutability).
    pub const NOTES: &str = "PSYNC_CHECK_NOTES";
    /// The linked resolution of deferred trait methods (`linked.json`), when a previous run
    /// produced one: the driver then checks `dyn` calls against every implementation.
    pub const LINKED: &str = "PSYNC_LINKED";
    /// Read by the macro: the facts file to schedule with.
    pub const FACTS: &str = "PSYNC_FACTS";
    /// Read by the macro (through `option_env!`, so cargo rebuilds when it changes): a hash of
    /// the facts file.
    pub const FACTS_STAMP: &str = "PSYNC_FACTS_STAMP";
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sixth facts field: the written arguments, unioned over builds of one site; unknown
    /// in any build leaves the field out.
    #[test]
    fn facts_text_writes_args() {
        let text = |builds: &[Option<Vec<usize>>]| {
            let crates: Vec<CrateSummaries> = builds
                .iter()
                .map(|w| {
                    let mut c = CrateSummaries::default();
                    c.calls.insert(
                        "s".into(),
                        CallFact {
                            name: "f".into(),
                            writes_args: w.clone(),
                            ..Default::default()
                        },
                    );
                    c
                })
                .collect();
            facts_text(&crates, &link(&crates))
        };
        assert_eq!(text(&[Some(vec![])]), "s\tf\t0\t0\t\t\n");
        assert_eq!(
            text(&[Some(vec![2]), Some(vec![0, 2])]),
            "s\tf\t0\t0\t\t0,2\n"
        );
        assert_eq!(text(&[Some(vec![1]), None]), "s\tf\t0\t0\t\n");
    }

    fn fx(domain: Domain, access: Access, target: Option<&str>) -> Effect {
        Effect {
            domain,
            access,
            target: target.map(Into::into),
            via: Via::default(),
            arg: None,
            passed: false,
        }
    }

    /// A summary file writes each shared tail once and reads back the same chains; a file in
    /// the older form (chains as lists, no table) still reads.
    #[test]
    fn summary_files_share_chain_tails() {
        let tail = Via::one("std::fs::write");
        let mut helper = fx(Domain::Fs, Access::Write, None);
        helper.via = tail.clone();
        helper.via.push_front("helper");
        let mut caller = helper.clone();
        caller.via.push_front("caller");
        let mut env = fx(Domain::Env, Access::Read, Some("HOME"));
        env.via = ["caller", "std::env::var"].into_iter().collect();
        let mut s = CrateSummaries {
            crate_name: "app".into(),
            ..Default::default()
        };
        for (k, e) in [("h", vec![helper.clone()]), ("c", vec![caller, env])] {
            s.functions.insert(
                k.into(),
                FnSummary {
                    path: k.into(),
                    effects: e,
                    opaque: vec![],
                    panics: false,
                    deferred: vec![],
                },
            );
        }
        s.calls.insert(
            "src/lib.rs:1:1".into(),
            CallFact {
                callee: "helper".into(),
                effects: vec![helper],
                ..Default::default()
            },
        );
        let text = s.to_json().unwrap();
        // Hops "caller", "helper", "std::fs::write", "std::env::var" once each; "std::fs::write"
        // is one node, under both of its callers.
        assert!(
            text.starts_with(r#"{"chains":{"hops":["#),
            "the table comes first: {text}"
        );
        assert_eq!(text.matches("std::fs::write").count(), 1, "{text}");
        assert_eq!(text.matches("\"caller\"").count(), 1, "{text}");
        let back = CrateSummaries::from_json(&text).unwrap();
        let chains = |s: &CrateSummaries| -> Vec<String> {
            let mut out: Vec<String> = s
                .functions
                .values()
                .flat_map(|f| &f.effects)
                .chain(s.calls.values().flat_map(|c| &c.effects))
                .map(Effect::path)
                .collect();
            out.sort();
            out
        };
        assert_eq!(chains(&back), chains(&s));
        assert_eq!(
            chains(&back),
            [
                "caller -> helper -> std::fs::write",
                "caller -> std::env::var",
                "helper -> std::fs::write",
                "helper -> std::fs::write",
            ]
        );
        // Without the table: chains as lists, as before (and as `linked.json` keeps them).
        let plain = serde_json::to_string(&s).unwrap();
        assert!(!plain.contains("\"chains\""), "{plain}");
        assert!(
            plain.contains(r#""via":["helper","std::fs::write"]"#),
            "{plain}"
        );
        assert_eq!(
            chains(&CrateSummaries::from_json(&plain).unwrap()),
            chains(&s)
        );
        // A node number with no table is an error, not an empty chain.
        let broken = text.replacen(r#""chains""#, r#""unused""#, 1);
        assert!(CrateSummaries::from_json(&broken).is_err());
    }

    #[test]
    fn conflicts() {
        let w = fx(Domain::Fs, Access::Write, Some("out/a"));
        assert!(conflict(&w, &fx(Domain::Fs, Access::Read, Some("out"))));
        assert!(!conflict(&w, &fx(Domain::Fs, Access::Read, Some("other"))));
        assert!(conflict(&w, &fx(Domain::Fs, Access::Read, None)));
        assert!(!conflict(
            &fx(Domain::Fs, Access::Read, None),
            &fx(Domain::Fs, Access::Read, None)
        ));
        let process = fx(Domain::Process, Access::Write, None);
        assert!(conflict(&process, &w));
        // Book, "Effects and summaries", exercise 4: a child process cannot touch this
        // process's memory or environment, so only an environment write orders it.
        assert!(!conflict(
            &process,
            &fx(Domain::State("CACHE".into()), Access::Write, None)
        ));
        assert!(!conflict(&process, &fx(Domain::Env, Access::Read, None)));
        assert!(conflict(&process, &fx(Domain::Env, Access::Write, None)));
        let api = |a| fx(Domain::Service("kube::Api".into()), a, None);
        assert!(conflict(&api(Access::Write), &api(Access::Read)));
        assert!(!conflict(
            &api(Access::Write),
            &fx(Domain::Service("s3".into()), Access::Write, None)
        ));
    }

    /// A `dyn` call whose implementation calls through a function pointer is unknown: the
    /// implementation's effects are a lower bound. Before, `link` kept the effects and dropped
    /// the opacity, so the call read as fully known (none of its effects seen, none feared).
    #[test]
    fn an_opaque_implementation_keeps_a_dyn_call_unknown() {
        let summary = |opaque: &[&str], deferred: &[&str]| FnSummary {
            path: "x".into(),
            effects: vec![fx(Domain::Fs, Access::Read, Some("a"))],
            opaque: opaque.iter().map(|s| s.to_string()).collect(),
            panics: false,
            deferred: deferred.iter().map(|s| s.to_string()).collect(),
        };
        let krate =
            |functions: Vec<(&str, FnSummary)>, impls: Vec<(&str, Vec<&str>)>| CrateSummaries {
                functions: functions
                    .into_iter()
                    .map(|(k, f)| (k.to_string(), f))
                    .collect(),
                impls: impls
                    .into_iter()
                    .map(|(t, is)| (t.to_string(), is.iter().map(|i| i.to_string()).collect()))
                    .collect(),
                ..Default::default()
            };
        let call = |t: &str| CallFact {
            deferred: vec![t.into()],
            ..Default::default()
        };
        let opaque_of =
            |crates: &[CrateSummaries], t: &str| resolve_call(&call(t), &link(crates)).2;
        // `Saver::save`, implemented once, through a function pointer.
        let pointer = krate(
            vec![(
                "Disk::save",
                summary(&["call through a function pointer in Disk::save"], &[]),
            )],
            vec![("Saver::save", vec!["Disk::save"])],
        );
        assert!(opaque_of(&[pointer], "Saver::save"));
        // Seen through, one level down: an implementation that calls a trait with no
        // implementation in the build.
        let nested = krate(
            vec![("Disk::save", summary(&[], &["Sink::put"]))],
            vec![("Saver::save", vec!["Disk::save"])],
        );
        assert!(opaque_of(&[nested], "Saver::save"));
        // Everything seen: known, with the implementation's effects.
        let seen = krate(
            vec![("Disk::save", summary(&[], &[]))],
            vec![("Saver::save", vec!["Disk::save"])],
        );
        let (effects, _, opaque) = resolve_call(&call("Saver::save"), &link(&[seen]));
        assert!(!opaque);
        assert_eq!(effects.len(), 1);
    }
}
