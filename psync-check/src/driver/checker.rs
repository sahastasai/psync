//! The checks of `#[psync::graph]` rewrites against the compiled code: `Checker`.

use super::*;

/// One chain of a concurrent level, as the macro tagged it.
pub(crate) struct Chain {
    pub(crate) body: DefId,
    /// The synchronous tail the macro split off the chain (`tailed`), run on a thread after
    /// `body`: its effects are the chain's too.
    pub(crate) tail: Option<DefId>,
    /// Its first and last statements, in program order within the region.
    pub(crate) order: u64,
    pub(crate) last: u64,
    pub(crate) exits: bool,
    /// Its first statement that may exit early (when `exits`).
    pub(crate) exit_at: u64,
    pub(crate) spec: bool,
    pub(crate) indep: bool,
    /// A job of synchronous code (`job_at`), not a future: it cannot be dropped halfway.
    pub(crate) sync: bool,
    pub(crate) span: Span,
    /// The chains (by first statement) it waits for at run time when their file paths overlap
    /// (`gated_by::<ON, PAIRS>()` in its body, with `PAIRS > 0`).
    pub(crate) gated_by: Vec<u64>,
}

/// A prefetched loop prefix, as the macro tagged it.
pub(crate) struct Prefix {
    pub(crate) body: DefId,
    pub(crate) terminates: bool,
    pub(crate) spec: bool,
}

pub struct Checker<'a, 'tcx> {
    pub analyzer: &'a mut Analyzer<'tcx>,
    pub findings: CrateFindings,
    pub(crate) notes: bool,
    pub(crate) deny: bool,
    /// `consistency = "strict"` in the crate's `psync.toml`.
    pub(crate) strict: bool,
    /// `files = "distinct"` (refused under `strict`): differently spelled paths name different
    /// files. Without it they may name one file, and a pair with a write conflicts.
    pub(crate) files_distinct: bool,
}

/// A top-level `key = "value"` of the crate's `psync.toml`.
pub(crate) fn psync_toml(key: &str) -> Option<String> {
    let text = std::env::var_os("CARGO_MANIFEST_DIR")
        .and_then(|d| std::fs::read_to_string(Path::new(&d).join("psync.toml")).ok())?;
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").replace(' ', ""))
        .take_while(|l| !l.starts_with('['))
        .find_map(|l| {
            let v = l.strip_prefix(key)?.strip_prefix('=')?;
            Some(v.trim_matches('"').to_string())
        })
}

impl<'a, 'tcx> Checker<'a, 'tcx> {
    pub fn new(analyzer: &'a mut Analyzer<'tcx>) -> Self {
        let tcx = analyzer.tcx;
        Self {
            analyzer,
            findings: CrateFindings {
                crate_name: tcx.crate_name(LOCAL_CRATE).to_string(),
                ..Default::default()
            },
            notes: std::env::var(env::NOTES).is_ok_and(|v| v == "1"),
            deny: std::env::var(env::DENY).is_ok_and(|v| v == "1"),
            strict: psync_toml("consistency").as_deref() == Some("strict"),
            files_distinct: psync_toml("files").as_deref() == Some("distinct"),
        }
    }

    /// Check every rewritten function of the crate.
    pub fn run(&mut self) {
        let tcx = self.analyzer.tcx;
        let owners: Vec<LocalDefId> = tcx.hir_body_owners().collect();
        for owner in owners {
            self.check_shared(owner);
            let def_id = owner.to_def_id();
            if !self.analyzer.has_body(def_id) {
                continue;
            }
            let (levels, prefixes) = self.markers(def_id);
            if !levels.is_empty() || !prefixes.is_empty() {
                let entry = self
                    .findings
                    .functions
                    .entry(display_path(tcx, def_id))
                    .or_default();
                entry.0 += levels.len();
                entry.1 += prefixes.len();
            }
            for (_, chains) in levels {
                self.findings.checked_levels += 1;
                self.check_level(def_id, &chains);
            }
            for prefix in prefixes {
                self.findings.checked_loops += 1;
                self.check_prefix(def_id, &prefix);
            }
        }
        // P5: the schedule the compiled code runs is the one the macro planned.
        let planned = validate::plans(tcx);
        let (matched, mismatches) =
            validate::validate(tcx, &planned, &mut |d| self.analyzer.body_call_effects(d));
        self.findings.validated_regions += matched.len();
        let with_facts = std::env::var_os(env::FACTS).is_some();
        for plan in matched {
            // Where the function is written: for one a `macro_rules!` builds (`example!`), the
            // call, not the macro.
            let span = tcx.def_span(plan.function).source_callsite();
            let Some(file) = source_file(tcx, span) else {
                continue;
            };
            self.findings.validated.push(psync_check::Validated {
                file,
                function: tcx.item_name(plan.function).to_string(),
                plan: plan.text.clone(),
                facts: with_facts,
            });
        }
        // P5 for prefetched loops.
        let loops = validate::loop_plans(tcx);
        let (matched, loop_mismatches) = validate::validate_loops(tcx, &loops);
        self.findings.validated_loops += matched.len();
        for plan in matched {
            let span = tcx.def_span(plan.function).source_callsite();
            let Some(file) = source_file(tcx, span) else {
                continue;
            };
            self.findings.validated.push(psync_check::Validated {
                file,
                function: tcx.item_name(plan.function).to_string(),
                plan: plan.text.clone(),
                facts: with_facts,
            });
        }
        for m in mismatches.into_iter().chain(loop_mismatches) {
            self.report(
                Severity::Warning,
                "cert-mismatch",
                m.function,
                tcx.def_span(m.function),
                format!(
                    "region {}: {}; the certified schedule is not the compiled one (P5)",
                    m.region, m.why
                ),
                None,
            );
        }
    }

    /// `const __PSYNC_P11A: &str = "services"`: the macro overlapped calls on these services with
    /// no check, which is correct only if no other client depends on their order. A note, or an
    /// error under `consistency = "strict"` in the crate's `psync.toml`.
    pub(crate) fn check_shared(&mut self, owner: LocalDefId) {
        let tcx = self.analyzer.tcx;
        if tcx.def_kind(owner) != DefKind::Const
            || tcx
                .opt_item_name(owner.to_def_id())
                .is_none_or(|n| n.as_str() != "__PSYNC_P11A")
        {
            return;
        }
        let rustc_hir::ExprKind::Lit(lit) = tcx.hir_body_owned_by(owner).value.kind else {
            return;
        };
        let rustc_ast::LitKind::Str(services, _) = lit.node else {
            return;
        };
        let strict = self.strict;
        let function = tcx.parent(owner.to_def_id());
        self.report(
            if strict {
                Severity::Warning
            } else {
                Severity::Note
            },
            "shared-world",
            function,
            tcx.def_span(function),
            format!(
                "calls on {services} run at once: correct only if no other client depends on \
                 their order (premise P11a); use `snapshot(..)` to check it, or \
                 `consistency = strict` to keep it"
            ),
            None,
        );
    }

    /// The tagged levels and loop prefixes in one body.
    pub(crate) fn markers(&self, def_id: DefId) -> (Vec<(u64, Vec<Chain>)>, Vec<Prefix>) {
        markers(self.analyzer.tcx, def_id)
    }
}

/// What the macro made concurrent in one body, read back from its markers: each join's chains
/// (`maybe_done_at`, `job_at`), by level, and each prefetched loop prefix (`over_at`).
pub(crate) fn markers(tcx: TyCtxt<'_>, def_id: DefId) -> (Vec<(u64, Vec<Chain>)>, Vec<Prefix>) {
    {
        let body = tcx.optimized_mir(def_id);
        let mut levels: Vec<(u64, Vec<Chain>)> = Vec::new();
        let mut prefixes = Vec::new();
        let mut tails: Vec<(DefId, DefId)> = Vec::new();
        for data in body.basic_blocks.iter() {
            let terminator = data.terminator();
            let TerminatorKind::Call { func, .. } = &terminator.kind else {
                continue;
            };
            let Some((callee, gargs)) = func.const_fn_def() else {
                continue;
            };
            if tcx.crate_name(callee.krate).as_str() != "psync" {
                continue;
            }
            let name = tcx.item_name(callee);
            let span = terminator.source_info.span;
            let value = |i: usize| match gargs.const_at(i).kind() {
                ty::ConstKind::Value(v) => Some(v),
                _ => None,
            };
            let usize_at = |i: usize| value(i)?.try_to_target_usize(tcx);
            let bool_at = |i: usize| value(i)?.try_to_bool();
            match name.as_str() {
                // A future of an async level, or a job of a synchronous one.
                "maybe_done_at" | "job_at" => {
                    let (
                        Some(level),
                        Some(order),
                        Some(last),
                        Some(exits),
                        Some(exit_at),
                        Some(spec),
                        Some(indep),
                    ) = (
                        usize_at(0),
                        usize_at(1),
                        usize_at(2),
                        bool_at(3),
                        usize_at(4),
                        bool_at(5),
                        bool_at(6),
                    )
                    else {
                        continue;
                    };
                    let Some(body) = coroutine_of(gargs.type_at(7)) else {
                        continue;
                    };
                    let gated_by = gated_by_of(tcx, body);
                    let chain = Chain {
                        gated_by,
                        body,
                        tail: None,
                        order,
                        last,
                        exits,
                        exit_at,
                        spec,
                        indep,
                        sync: name.as_str() == "job_at",
                        span,
                    };
                    match levels.iter_mut().find(|(l, _)| *l == level) {
                        Some((_, chains)) => chains.push(chain),
                        None => levels.push((level, vec![chain])),
                    }
                }
                // A chain split at its last await: the head's future (a coroutine inside the
                // first type argument) and the tail closure (the second).
                "tailed" => {
                    let head = gargs.type_at(0).walk().find_map(|g| match g.kind() {
                        ty::GenericArgKind::Type(t) => match t.kind() {
                            ty::Coroutine(d, _) => Some(*d),
                            _ => None,
                        },
                        _ => None,
                    });
                    if let (Some(head), Some(tail)) = (head, coroutine_of(gargs.type_at(1))) {
                        tails.push((head, tail));
                    }
                }
                "over_at" => {
                    let (Some(terminates), Some(spec)) = (bool_at(1), bool_at(2)) else {
                        continue;
                    };
                    let Some(body) = coroutine_of(gargs.type_at(5)) else {
                        continue;
                    };
                    prefixes.push(Prefix {
                        body,
                        terminates,
                        spec,
                    });
                }
                _ => {}
            }
        }
        for (_, chains) in &mut levels {
            chains.sort_by_key(|c| c.order);
            for c in chains.iter_mut() {
                c.tail = tails.iter().find(|(h, _)| *h == c.body).map(|(_, t)| *t);
            }
        }
        (levels, prefixes)
    }
}

impl<'a, 'tcx> Checker<'a, 'tcx> {
    pub(crate) fn check_level(&mut self, function: DefId, chains: &[Chain]) {
        // A chain's effects are its body's and, when the macro split it, its tail's.
        let summaries: Vec<Rc<Summary>> = chains
            .iter()
            .map(|c| {
                let head = self.analyzer.summarize(c.body);
                let Some(tail) = c.tail else {
                    return head;
                };
                let tail = self.analyzer.summarize(tail);
                let mut both = (*head).clone();
                both.effects.extend(tail.effects.iter().cloned());
                both.opaque.extend(tail.opaque.iter().cloned());
                both.panics |= tail.panics;
                both.deferred.extend(tail.deferred.iter().cloned());
                Rc::new(both)
            })
            .collect();
        for (j, later) in chains.iter().enumerate() {
            for (i, earlier) in chains[..j].iter().enumerate() {
                // Two chains touch the same resource, at least one writing.
                // Hidden state is no outside resource: `independent` does not cover it. A gate
                // orders the pair at run time when the files they name overlap, so the file
                // effects it compares are not a conflict; everything else is.
                {
                    let gated = later.gated_by.contains(&earlier.order)
                        || earlier.gated_by.contains(&later.order);
                    // Differently spelled paths may name one file: a conflict, unless the
                    // project declares them distinct (`files = "distinct"`, refused under
                    // `consistency = "strict"`); then the pair relies on that premise.
                    let distinct = self.files_distinct && !self.strict;
                    let find = |alias: bool| {
                        summaries[i].effects.iter().find_map(|a| {
                            summaries[j]
                                .effects
                                .iter()
                                .find(|b| {
                                    let (x, y) = (&a.effect, &b.effect);
                                    let state = is_state(x) || is_state(y);
                                    (state || !(earlier.indep || later.indep))
                                        && (self.chains_conflict(function, earlier, later, x, y)
                                            || alias
                                                && files_may_alias(x, y)
                                                && !self.observed_effect(function, earlier, x)
                                                && !self.observed_effect(function, later, y))
                                        && !(gated && keyed(x) && keyed(y))
                                })
                                .map(|b| (a, b))
                        })
                    };
                    let pair = find(!distinct);
                    if pair.is_none()
                        && distinct
                        && let Some((a, b)) = find(true)
                    {
                        self.report(
                            Severity::Note,
                            "distinct-files",
                            function,
                            b.span,
                            format!(
                                "relies on: distinct paths name distinct files (`files = \"distinct\"` \
                                 in psync.toml): this does `{}` (via {}), the other does `{}` (via {})",
                                b.effect.describe(),
                                b.effect.path(),
                                a.effect.describe(),
                                a.effect.path()
                            ),
                            Some((a.span, "the other path".to_string())),
                        );
                    }
                    if let Some((a, b)) = pair {
                        let alias = !conflict(&a.effect, &b.effect)
                            && files_may_alias(&a.effect, &b.effect);
                        let output = a.effect.domain == Domain::Output;
                        let state = is_state(&a.effect);
                        self.report(
                            if output {
                                Severity::Note
                            } else {
                                Severity::Warning
                            },
                            if output {
                                "output-order"
                            } else if state {
                                "shared-state"
                            } else {
                                "conflict"
                            },
                            function,
                            b.span,
                            format!(
                                "psync runs this concurrently with other work that has a \
                                 conflicting effect: this does `{}` (via {}), the other does `{}` \
                                 (via {})",
                                b.effect.describe(),
                                b.effect.path(),
                                a.effect.describe(),
                                a.effect.path()
                            ) + if alias {
                                "; the paths differ, but may name one file (a link, `..`): order \
                                 them, or declare `files = \"distinct\"` in psync.toml"
                            } else {
                                ""
                            },
                            Some((a.span, "the conflicting effect".to_string())),
                        );
                    }
                }
            }
        }
        // A write runs before a statement that may exit, earlier in program order, is known not
        // to: sequential code would not have run it. That needs a member of the writing chain
        // after the exit (chains are interleaved in program order, so either may come first). A
        // panic in a chain's callees (`unwrap`, `expect`, `panic!` in the user's code) is an exit
        // too, although the macro's tokens do not show it, from any of its statements.
        for (j, later) in chains.iter().enumerate() {
            for (i, earlier) in chains.iter().enumerate() {
                if i == j {
                    continue;
                }
                let panics = summaries[i].panics;
                let leaves_at = match (earlier.exits, panics) {
                    (_, true) => earlier.order,
                    (true, false) => earlier.exit_at,
                    (false, false) => continue,
                };
                if later.last <= leaves_at {
                    continue;
                }
                let panics = !earlier.exits && panics;
                if !later.spec
                    && let Some(w) = summaries[j]
                        .effects
                        .iter()
                        .find(|l| self.real_write(function, later, &l.effect))
                {
                    let how = if panics { "may panic" } else { "exits early" };
                    self.report(
                        Severity::Warning,
                        "speculative-write",
                        function,
                        w.span,
                        format!(
                            "psync starts this before knowing whether an earlier statement {how}, \
                             and it does `{}` (via {}); sequential code would not have done it \
                             after that exit. Mark it `#[psync::speculate]` if that is harmless, \
                             or `#[psync::seq]`",
                            w.effect.describe(),
                            w.effect.path()
                        ),
                        Some((
                            user_span(self.analyzer.tcx, earlier.body).unwrap_or(earlier.span),
                            "the earlier work that may exit".to_string(),
                        )),
                    );
                }
            }
        }
        self.check_interior(function, chains);
        // A synchronous level runs its first job on the calling thread and the others on pool
        // threads: a later job that reaches a `thread_local!` sees another thread's copy.
        if chains.len() >= 2 && chains.iter().all(|c| c.sync) {
            let first = (0..chains.len()).min_by_key(|&k| chains[k].order);
            for (k, s) in summaries.iter().enumerate() {
                if Some(k) == first {
                    continue;
                }
                let Some(l) = s
                    .effects
                    .iter()
                    .find(|l| matches!(l.effect.domain, Domain::Thread(_)))
                else {
                    continue;
                };
                let tcx = self.analyzer.tcx;
                let span = user_span(tcx, chains[k].body).unwrap_or(chains[k].span);
                let key = match &l.effect.domain {
                    Domain::Thread(p) if !p.is_empty() => format!("`{p}`"),
                    _ => "a thread-local".to_string(),
                };
                self.report(
                    Severity::Warning,
                    "thread",
                    function,
                    span,
                    format!(
                        "psync runs this on a pool thread, but it reads or writes {key} (via {}): \
                         there it sees that thread's copy, not the calling thread's. Mark it \
                         `#[psync::seq]`, or drop its `#[psync::par]`",
                        l.effect.path()
                    ),
                    None,
                );
            }
        }
        // Cancellation: dropping the function's future mid-join interrupts every chain at once.
        let writers: Vec<usize> = summaries
            .iter()
            .enumerate()
            .filter(|(k, s)| {
                s.effects
                    .iter()
                    .any(|l| self.real_write(function, &chains[*k], &l.effect))
            })
            .map(|(k, _)| k)
            .collect();
        // A synchronous function is not cancelled: its jobs run to the end.
        if writers.len() >= 2 && !chains.iter().all(|c| c.sync) {
            let tcx = self.analyzer.tcx;
            let span = |k: usize| user_span(tcx, chains[k].body).unwrap_or(chains[k].span);
            self.report(
                Severity::Note,
                "cancellation",
                function,
                span(writers[1]),
                format!(
                    "psync runs {} chains that write concurrently: if this function's future is \
                     dropped (a timeout, `select!`), each may stop halfway, where sequential code \
                     had at most one write in progress",
                    writers.len()
                ),
                Some((span(writers[0]), "another chain that writes".to_string())),
            );
        }
    }

    /// The variable of the annotated function that a chain's capture `k` holds.
    pub(crate) fn capture_var(&self, chain: &Chain, k: usize) -> Option<rustc_hir::HirId> {
        let local = chain.body.as_local()?;
        let captures = self.analyzer.tcx.closure_captures(local);
        captures.get(k).map(|c| c.get_root_variable())
    }

    /// `observe(x)` on the annotated function: the state behind `x` is measured on purpose.
    pub(crate) fn observed_var(&self, function: DefId, var: rustc_hir::HirId) -> bool {
        let tcx = self.analyzer.tcx;
        let name = tcx.hir_name(var).to_string();
        self.analyzer.statics.observed.contains(&(function, name))
    }

    /// The state behind chain capture `arg` is measured on purpose.
    pub(crate) fn observed_effect(&self, function: DefId, chain: &Chain, e: &Effect) -> bool {
        match (&e.domain, e.arg) {
            (Domain::Observed(_), _) => true,
            (Domain::State(s), Some(k)) if s.is_empty() => self
                .capture_var(chain, k)
                .is_some_and(|v| self.observed_var(function, v)),
            _ => false,
        }
    }

    /// A write that sequential code would not have done after an earlier exit, or that may stop
    /// halfway when the future is dropped: not output, not state measured on purpose.
    pub(crate) fn real_write(&self, function: DefId, chain: &Chain, e: &Effect) -> bool {
        e.writes() && e.domain != Domain::Output && !self.observed_effect(function, chain, e)
    }

    /// Whether effects of two chains of one level conflict. The state behind two captures is the
    /// same only if they hold the same variable of the annotated function.
    pub(crate) fn chains_conflict(
        &self,
        function: DefId,
        x: &Chain,
        y: &Chain,
        a: &Effect,
        b: &Effect,
    ) -> bool {
        if self.observed_effect(function, x, a) || self.observed_effect(function, y, b) {
            return false;
        }
        if let (Domain::State(p), Domain::State(q)) = (&a.domain, &b.domain)
            && p.is_empty()
            && q.is_empty()
            && let (Some(i), Some(j)) = (a.arg, b.arg)
            && let (Some(u), Some(v)) = (self.capture_var(x, i), self.capture_var(y, j))
        {
            return (a.writes() || b.writes()) && u == v;
        }
        conflict(a, b)
    }

    pub(crate) fn check_prefix(&mut self, function: DefId, prefix: &Prefix) {
        let summary = self.analyzer.summarize(prefix.body);
        self.check_prefix_items(function, prefix, &summary);
        if !prefix.terminates || prefix.spec {
            return;
        }
        if let Some(w) = summary.effects.iter().find(|l| {
            l.effect.writes()
                && l.effect.domain != Domain::Output
                && !matches!(l.effect.domain, Domain::Observed(_))
        }) {
            let tcx = self.analyzer.tcx;
            let primary = if w.span.from_expansion() {
                user_span(tcx, prefix.body).unwrap_or(w.span)
            } else {
                w.span
            };
            self.report(
                Severity::Warning,
                "loop-speculative-write",
                function,
                primary,
                format!(
                    "psync runs this loop's prefix for every item before the loop body runs, \
                     and the body can end the loop early, but the prefix does `{}` (via {}). \
                     Sequential code would not do it for items after the exit. Mark the loop \
                     `#[psync::speculate]` if that is harmless",
                    w.effect.describe(),
                    w.effect.path()
                ),
                None,
            );
        }
    }

    /// Prefix capture `k` holds a variable of the annotated function, not the loop item (the
    /// prefix closure's parameter): every item's prefix reaches the same state through it.
    /// `observe(x)` bindings are measured on purpose and skipped.
    pub(crate) fn shared_capture(&self, function: DefId, prefix: &Prefix, k: usize) -> bool {
        let tcx = self.analyzer.tcx;
        let (Some(body), Some(owner)) = (prefix.body.as_local(), function.as_local()) else {
            return false;
        };
        tcx.closure_captures(body).get(k).is_some_and(|c| {
            let var = c.get_root_variable();
            tcx.hir_enclosing_body_owner(var) == owner && !self.observed_var(function, var)
        })
    }

    /// The prefixes of different items run at once, so a prefix must not write an object that is
    /// the same for every item (P3's `hpp`, `verify/Loops.lean`: `prefetch_needs_distinct`). The
    /// macro refuses such a write when it sees it in the loop's tokens; this finds the ones hidden
    /// in callees: a constant target (`fs::write("log", ..)`) or a workspace `static`. A target
    /// the summary does not know (`format!("{dir}/x")`) is taken to depend on the item, as the
    /// macro takes it.
    pub(crate) fn check_prefix_items(
        &mut self,
        function: DefId,
        prefix: &Prefix,
        summary: &Summary,
    ) {
        let same_every_item = |e: &Effect| {
            e.writes()
                && e.domain != Domain::Output
                && !matches!(e.domain, Domain::Observed(_))
                && (e.target.is_some()
                    || matches!(&e.domain, Domain::State(p) if !p.is_empty())
                    || matches!(&e.domain, Domain::State(p) if p.is_empty())
                        && e.arg
                            .is_some_and(|k| self.shared_capture(function, prefix, k)))
        };
        let Some(w) = summary.effects.iter().find(|l| same_every_item(&l.effect)) else {
            return;
        };
        let tcx = self.analyzer.tcx;
        let primary = if w.span.from_expansion() {
            user_span(tcx, prefix.body).unwrap_or(w.span)
        } else {
            w.span
        };
        self.report(
            Severity::Warning,
            "loop-prefix-conflict",
            function,
            primary,
            format!(
                "psync runs this loop's prefix for many items at once, but the prefix does `{}` \
                 (via {}), which is the same for every item: the items' writes race, and the last \
                 one need not be the last item's. Mark the loop `#[psync::seq]`",
                w.effect.describe(),
                w.effect.path()
            ),
            None,
        );
    }

    /// Two chains that share a `Cell`, `RefCell`, `Mutex` or atomic interleave their updates.
    pub(crate) fn check_interior(&mut self, function: DefId, chains: &[Chain]) {
        let tcx = self.analyzer.tcx;
        let mut seen: HashMap<rustc_hir::HirId, (usize, Span)> = HashMap::new();
        for (k, chain) in chains.iter().enumerate() {
            let Some(local) = chain.body.as_local() else {
                continue;
            };
            for captured in tcx.closure_captures(local) {
                let var = captured.get_root_variable();
                let ty = captured.place.ty();
                let Some(kind) = interior_kind(tcx, ty) else {
                    continue;
                };
                match seen.get(&var) {
                    Some((other, other_span)) if *other != k => {
                        let name = tcx.hir_name(var);
                        let other_span = *other_span;
                        self.report(
                            Severity::Note,
                            "interior-mutability",
                            function,
                            captured.get_path_span(tcx),
                            format!(
                                "psync runs concurrent chains that both use `{name}`, a `{kind}`: their reads and \
                                 updates now interleave instead of happening in program order"
                            ),
                            Some((other_span, "also used here".to_string())),
                        );
                    }
                    Some(_) => {}
                    None => {
                        seen.insert(var, (k, captured.get_path_span(tcx)));
                    }
                }
            }
        }
    }

    pub(crate) fn report(
        &mut self,
        severity: Severity,
        kind: &str,
        function: DefId,
        span: Span,
        message: String,
        secondary: Option<(Span, String)>,
    ) {
        if severity == Severity::Note && !self.notes {
            return;
        }
        let tcx = self.analyzer.tcx;
        let dcx = tcx.dcx();
        let mut diag = match severity {
            // A shared-world warning exists only under `consistency = "strict"`: always an error.
            // So is a schedule the compiled code does not run as planned (P5).
            Severity::Warning if self.deny || kind == "shared-world" || kind == "cert-mismatch" => {
                dcx.struct_span_err(span, message.clone())
            }
            Severity::Warning => dcx.struct_span_warn(span, message.clone()),
            Severity::Note => dcx.struct_span_note(span, message.clone()),
        };
        if let Some((s, label)) = &secondary {
            diag.span_note(*s, label.clone());
        }
        diag.note(format!(
            "in the code `#[psync::graph]` generated for `{}`",
            display_path(tcx, function)
        ));
        diag.emit();
        let location = tcx.sess.source_map().span_to_diagnostic_string(span);
        // `#[psync::seq]` does not fix an overlap on a shared service: `snapshot(..)` or
        // `consistency = strict` does.
        // Nor does it fix a mismatch between plan and code, which is psync's error, not the user's.
        let fix =
            (severity == Severity::Warning && kind != "shared-world" && kind != "cert-mismatch")
                .then(|| seq_fix(tcx, span, kind.starts_with("loop-")))
                .flatten();
        self.findings.findings.push(Finding {
            severity,
            kind: kind.to_string(),
            message,
            location,
            function: display_path(tcx, function),
            fix,
        });
    }

    pub fn write_findings(&self) {
        let Some(dir) = std::env::var_os(env::FINDINGS).map(PathBuf::from) else {
            return;
        };
        let file = dir.join(format!("{}.json", self.findings.crate_name));
        // A crate with nothing concurrent left must not keep findings from an earlier run.
        if self.findings.checked_levels == 0 && self.findings.checked_loops == 0 {
            let _ = std::fs::remove_file(file);
            return;
        }
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(json) = serde_json::to_string_pretty(&self.findings) {
            let _ = std::fs::write(file, json);
        }
    }
}

/// Code that `#[psync::graph]` wrote, not the user: its spans come from the macro's expansion.
pub(crate) fn psync_generated(tcx: TyCtxt<'_>, span: Span) -> bool {
    span.from_expansion()
        && span
            .ctxt()
            .outer_expn_data()
            .macro_def_id
            .is_some_and(|d| tcx.crate_name(d.krate).as_str() == "psync_macros")
}

pub(crate) fn is_state(e: &Effect) -> bool {
    matches!(e.domain, Domain::State(_))
}

/// The body of an `async` block or async closure passed to a marker.
/// The `ON` of every `psync::__private::gated_by::<ON, PAIRS>()` call in a chain's body that
/// compares at least one pair (`PAIRS > 0`): a marker on a condition that compares nothing
/// gates nothing, and is ignored.
pub(crate) fn gated_by_of(tcx: TyCtxt<'_>, body: DefId) -> Vec<u64> {
    if !tcx.is_mir_available(body) {
        return Vec::new();
    }
    let mir = tcx.optimized_mir(body);
    mir.basic_blocks
        .iter()
        .filter_map(|data| {
            let TerminatorKind::Call { func, .. } = &data.terminator().kind else {
                return None;
            };
            let (callee, gargs) = func.const_fn_def()?;
            (tcx.crate_name(callee.krate).as_str() == "psync"
                && tcx.item_name(callee).as_str() == "gated_by")
                .then_some(())?;
            let usize_at = |i: usize| match gargs.const_at(i).kind() {
                ty::ConstKind::Value(v) => v.try_to_target_usize(tcx),
                _ => None,
            };
            (usize_at(1)? > 0).then_some(())?;
            usize_at(0)
        })
        .collect()
}

/// A file effect the macro's run-time gate compares: a direct `std::fs` call, or a callee's
/// write to the path the statement passes it (the gate keys on the call's argument).
pub(crate) fn keyed(effect: &Effect) -> bool {
    direct_fs(effect) || effect.domain == Domain::Fs && effect.passed
}

/// A file effect made by a call into a `fs` module from the chain itself (`fs::write(dst, ..)`,
/// `tokio::fs::read(src)`): what the macro saw in the tokens and compares at run time for a gate.
/// An effect reached through another function (a helper writing some other file) is not.
pub(crate) fn direct_fs(effect: &Effect) -> bool {
    effect.domain == Domain::Fs
        && effect
            .via
            .first()
            .is_some_and(|f| f.rsplit("::").nth(1) == Some("fs"))
}

pub(crate) fn coroutine_of(ty: Ty<'_>) -> Option<DefId> {
    match ty.kind() {
        ty::Coroutine(def_id, _) | ty::CoroutineClosure(def_id, _) | ty::Closure(def_id, _) => {
            Some(*def_id)
        }
        _ => None,
    }
}

/// `Some("RefCell")` when `ty`, behind references and shared pointers, is a cell, lock or atomic.
pub(crate) fn interior_kind<'tcx>(tcx: TyCtxt<'tcx>, mut ty: Ty<'tcx>) -> Option<String> {
    loop {
        match ty.kind() {
            ty::Ref(_, inner, _) => ty = *inner,
            ty::Adt(def, args) => {
                let path = tcx.def_path_str(def.did());
                let last = path.rsplit("::").next().unwrap_or(&path).to_string();
                if matches!(last.as_str(), "Rc" | "Arc" | "Box") && !args.is_empty() {
                    ty = args.type_at(0);
                    continue;
                }
                let interior = matches!(
                    last.as_str(),
                    "Cell" | "RefCell" | "OnceCell" | "UnsafeCell" | "Mutex" | "RwLock"
                ) || last.starts_with("Atomic");
                return interior.then_some(last);
            }
            _ => return None,
        }
    }
}

/// The outermost `select!`-like macro (the names of `AWAITING_MACROS` in psync-graph's classify.rs) whose
/// expansion wrote `span`, with the span of its call.
pub(crate) fn awaiting_macro(mut span: Span) -> Option<(String, Span)> {
    const NAMES: &[&str] = &["select", "select_biased", "join", "try_join"];
    let mut found = None;
    for _ in 0..64 {
        let data = span.ctxt().outer_expn_data();
        if data.is_root() {
            break;
        }
        if let rustc_span::ExpnKind::Macro(rustc_span::MacroKind::Bang, name) = data.kind
            && NAMES.contains(&name.as_str())
        {
            found = Some((name.to_string(), data.call_site));
        }
        span = data.call_site;
    }
    found
}
