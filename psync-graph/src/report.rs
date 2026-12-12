//! What the analysis found (`Report`), and `explain`, which prints it.

use super::*;

/// What the analysis found, for `explain` and external tooling (`psync-expand`).
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "cli", derive(serde::Serialize))]
pub struct Report {
    /// Every region with two or more awaits that was analyzed.
    pub regions: Vec<RegionReport>,
    /// Every `for` loop considered for prefetching.
    pub loops: Vec<LoopReport>,
    /// Await-containing statements kept in place, with the reason.
    pub barriers: Vec<String>,
    /// Unclassified calls were taken as writes (`strict`, or `calls = write..`).
    pub unclassified_writes: bool,
}

/// The graph and schedule of one region.
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "cli", derive(serde::Serialize))]
pub struct RegionReport {
    /// The region's statements, in program order.
    pub nodes: Vec<NodeReport>,
    /// `(from, to, reason)`: `to` waits for `from`.
    pub edges: Vec<(usize, usize, String)>,
    /// Fused chains: node indices in program order.
    pub chains: Vec<Vec<usize>>,
    /// Chain indices that run concurrently, level by level.
    pub levels: Vec<Vec<usize>>,
    /// Some level runs two or more chains concurrently.
    pub changed: bool,
    /// `(line, call)`: awaited calls whose effect psync could not tell from their names. They are
    /// assumed to read, unless the function is `strict`.
    pub unclassified: Vec<(usize, String)>,
    /// `(line, call)`: calls whose effect a guess decided, not the compiler's facts, a declared
    /// spec or a shipped rule (a name's verb, an unclassified call taken as a read, a call the
    /// facts do not describe completely). `cargo psync cert` certifies no region with one (P1).
    pub guessed: Vec<(usize, String)>,
    /// The certificate of this region's schedule: each node's places (see `verify/Cert.lean`).
    /// With `chains` and `levels`, `psync-cert` turns it into a Lean check.
    pub cert: Vec<CertNode>,
    /// Pairs of chains that run concurrently because their computed file paths differ when
    /// written, and that are ordered at run time if the paths turn out to overlap.
    pub runtime_checks: usize,
    /// Services this region calls at once from two chains with no check: correct only if no
    /// other client depends on the order of those calls (premise P11a, `verify/Shared.lean`).
    pub relies: Vec<String>,
    /// The plan embedded in the expansion (`__PSYNC_PLAN_<region>`), when `changed`: what
    /// `cargo psync check` compares with the compiled code (P5).
    pub plan: String,
}

/// One node as a certificate describes it: the places it may read and write, each a path of
/// segments. Two nodes are independent when neither writes a place the other reads or writes, and
/// places overlap when one is a prefix of the other.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "cli", derive(serde::Serialize))]
pub struct CertNode {
    /// The places it reads, each as its segments.
    pub reads: Vec<Vec<String>>,
    /// The places it writes, each as its segments.
    pub writes: Vec<Vec<String>>,
    /// Those of its places that hold state measured on purpose (`#[psync::observed]`,
    /// `observe(..)`): listed, and hidden from the check that the schedule is equivalent.
    pub observed: Vec<Vec<String>>,
}

/// One node of a region.
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "cli", derive(serde::Serialize))]
pub struct NodeReport {
    /// The statement as `explain` prints it.
    pub label: String,
    /// It awaits: async I/O the schedule may overlap.
    pub awaits: bool,
    /// Synchronous code: it blocks, and may run on another thread.
    pub blocks: bool,
    /// Async code: CPU work marked `#[psync::par]`, which runs on a thread as its chain's tail.
    #[cfg_attr(feature = "cli", serde(skip_serializing_if = "std::ops::Not::not"))]
    pub par: bool,
    /// An ordinary statement with possible side effects: it keeps its order relative to other
    /// effects, and if it can exit early, later statements wait for it.
    pub effect: bool,
    /// It contains `?`, `return`, `break` or `continue` that leave the statement.
    pub exits: bool,
    /// The statement's first source line (0 when spans carry no location).
    pub line: usize,
    /// The statement's last line (`line` for one on a single line).
    pub end_line: usize,
    /// Its effects on files, the network, services, processes and the environment.
    pub effects: Vec<String>,
    /// Its writes may run ahead of earlier exits (`#[psync::speculate]`).
    pub speculate: bool,
}

impl From<&classify::Node> for NodeReport {
    fn from(n: &classify::Node) -> Self {
        Self {
            label: n.label.clone(),
            awaits: n.awaits,
            blocks: n.blocks,
            par: n.par,
            effect: n.effect,
            exits: n.exits,
            line: n.line,
            end_line: n.end_line,
            effects: n.effects.iter().map(effects::Effect::describe).collect(),
            speculate: n.speculate,
        }
    }
}

/// One `for` loop and whether its iterations were prefetched.
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "cli", derive(serde::Serialize))]
pub struct LoopReport {
    /// The loop as `explain` prints it.
    pub label: String,
    /// Labels of the statements run ahead for each iteration.
    pub prefetched: Vec<String>,
    /// Their first and last source lines (0 when spans carry no location).
    pub prefetched_lines: Vec<(usize, usize)>,
    /// Of those statements, the awaits hoisted out of a statement's operands (`x += f().await`):
    /// the awaited expression's first line and column and last line and column. The rest of that
    /// statement stays in the body.
    #[cfg_attr(feature = "cli", serde(skip_serializing_if = "Vec::is_empty"))]
    pub prefetched_cols: Vec<(usize, usize, usize, usize)>,
    /// It was a loop directly inside a loop, rewritten as one loop over the pairs.
    #[cfg_attr(feature = "cli", serde(skip_serializing_if = "std::ops::Not::not"))]
    pub flattened: bool,
    /// How many items' prefixes may run at once (`#[psync::graph(bound = ..)]`).
    pub bound: usize,
    /// Whether psync rewrote the loop (prefetched it); if not, `reason` says why.
    pub changed: bool,
    /// Why the loop was left alone.
    pub reason: String,
    /// For a prefetched loop whose items name their own files: `checked at run time`, or why
    /// that could not be checked and distinct items are assumed.
    pub check: String,
    /// First source line of the loop (0 when spans carry no location).
    pub line: usize,
    /// Last source line of the loop.
    pub end_line: usize,
    /// Services the prefetched iterations call at once with no check (see
    /// [`RegionReport::relies`]).
    pub relies: Vec<String>,
    /// For a prefetched loop, the plan it embeds (`__PSYNC_LOOP_<k>`) for `cargo psync check` to
    /// validate: `loop prefix P rest R exits E`, with `E` the prefix statements that can exit
    /// (`0,2`, or `none`).
    pub plan: String,
    /// Calls in the prefix or the rest whose effect a guess decided: (line, call), as
    /// [`RegionReport::guessed`].
    pub guessed: Vec<(usize, String)>,
    /// For a prefetched loop, its certificate's places (P3, `verify/LoopCert.lean`).
    pub cert: Option<LoopCertNodes>,
    /// Under `#[psync::stream]`: `streamed`, or why the rests still wait for every prefix.
    pub stream: String,
}

/// A prefetched loop's certificate before interning: `PsyncLoop.LoopCert` with places as
/// segments. The segment `$item` stands for the current item's own object: two items' `$item` at
/// the same position are different objects (premise P3a, distinct items).
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "cli", derive(serde::Serialize))]
pub struct LoopCertNodes {
    /// One item's prefix.
    pub pre: CertNode,
    /// One item's rest.
    pub rest: CertNode,
    /// One item's carried part (fission); empty without fission.
    pub carried: CertNode,
    /// The prefix may exit (`?`, `return`, `break`, a panic).
    pub exits: bool,
    /// `#[psync::speculate]`: its writes may run past a possible exit, by the user's promise.
    pub speculate: bool,
    /// `#[psync::independent]`: items do not depend on each other, by the user's promise.
    pub independent: bool,
    /// The prefix's own places: its outputs and its exit slot.
    pub own: Vec<Vec<String>>,
    /// The carried part may exit.
    pub carried_exits: bool,
    /// Places that die when the function exits early.
    pub dead: Vec<Vec<String>>,
    /// Some effect's target is per item (`$item` on a `w/..` place): the certificate relies on
    /// P3a for it, unless the generated code compares the targets at run time.
    pub item_targets: bool,
    /// The loop was split (fission): its carried part runs for every item first, as a plain loop.
    pub fission: bool,
}

/// The report line for an unchecked overlap on shared services.
pub(crate) fn relies_line(services: &[String]) -> String {
    format!(
        "relies on P11a for {}: no other client may depend on the order of these calls \
         (`snapshot(..)` checks it, `consistency = strict` keeps it)",
        effects::relies_summary(services)
    )
}

/// The report as text: each region's statements, edges and levels, then each loop and what was
/// done with it (the output of `#[psync::graph(explain)]`).
pub fn explain(report: &Report) -> String {
    let mut out = String::new();
    for (r, region) in report.regions.iter().enumerate() {
        out += &format!(
            "  region {r}{}:\n",
            if region.changed { "" } else { " (unchanged)" }
        );
        for (i, n) in region.nodes.iter().enumerate() {
            out += &format!(
                "    n{i}: {}{}{}\n",
                n.label,
                if n.blocks {
                    " [blocks]"
                } else if n.par {
                    " [par]"
                } else if n.awaits {
                    " [await]"
                } else {
                    ""
                },
                if n.effects.is_empty() {
                    String::new()
                } else {
                    format!(" {{{}}}", n.effects.join("; "))
                }
            );
        }
        for (a, b, why) in &region.edges {
            out += &format!("    n{a} -> n{b} ({why})\n");
        }
        for (l, level) in region.levels.iter().enumerate() {
            let chains: Vec<String> = level
                .iter()
                .map(|c| {
                    region.chains[*c]
                        .iter()
                        .map(|n| format!("n{n}"))
                        .collect::<Vec<_>>()
                        .join("->")
                })
                .collect();
            out += &format!("    level {l}: {}\n", chains.join(" || "));
        }
        if !region.relies.is_empty() {
            out += &format!("    {}\n", relies_line(&region.relies));
        }
        if region.runtime_checks > 0 {
            out += &format!(
                "    targets compared at run time: {} pair(s) of chains wait for each other if \
                 their files, URLs or keys overlap\n",
                region.runtime_checks
            );
        }
    }
    for l in &report.loops {
        let what = if l.changed {
            let check = if l.check.is_empty() {
                String::new()
            } else {
                format!("; per-item targets {}", l.check)
            };
            let stream = if l.stream.is_empty() {
                String::new()
            } else {
                format!("; {}", l.stream)
            };
            format!(
                "prefetch [{}], {} at a time{check}{stream}",
                l.prefetched.join(", "),
                l.bound
            )
        } else {
            l.reason.clone()
        };
        out += &format!("  loop `{}`: {what}\n", l.label);
        if !l.relies.is_empty() {
            out += &format!("    {}\n", relies_line(&l.relies));
        }
    }
    let mut unclassified: Vec<String> = Vec::new();
    for region in &report.regions {
        for (_, call) in &region.unclassified {
            if !unclassified.contains(call) {
                unclassified.push(call.clone());
            }
        }
    }
    if !unclassified.is_empty() {
        let how = if report.unclassified_writes {
            "ordered writes to anything"
        } else {
            "assumed to read: `guess`"
        };
        let shown: Vec<String> = unclassified
            .iter()
            .map(|call| match suggestion(call) {
                Some(kind) => format!("{call} (looks like a {kind})"),
                None => call.clone(),
            })
            .collect();
        out += &format!("  unclassified ({how}): {}\n", shown.join(", "));
        if report.unclassified_writes && unclassified.iter().any(|c| suggestion(c).is_some()) {
            out += "  to declare one: `\"Type::method\" = \"read\"` under `[spec]` in psync.toml, \
                    or `#[psync::spec(read)]` at its first use\n";
        }
    }
    for b in &report.barriers {
        out += &format!("  barrier: {b}\n");
    }
    out
}

/// What an unclassified call's name suggests: the verb of the first of its `.`-separated methods
/// that has one.
pub(crate) fn suggestion(call: &str) -> Option<&'static str> {
    call.split('.').find_map(|name| {
        effects::verb_of(name).map(|v| match v {
            effects::Verb::Read => "read",
            effects::Verb::Write => "write",
            effects::Verb::Ordered => "ordered write",
        })
    })
}
