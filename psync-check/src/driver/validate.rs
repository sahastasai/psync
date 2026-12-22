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

/// A gate of a plan, `(waits, on, pairs)`: the first statement of the chain that waits, the first
/// statement of the chain it waits for, and how many pairs of targets the gate compares.
pub type Gate = (usize, usize, usize);

/// The plan as the macro embedded it: levels by `;`, chains by `|`, statements by `,`; gates
/// after ` gates ` as `waits<on:pairs`.
pub fn parse_plan(text: &str) -> Option<(Vec<Step>, Vec<Gate>)> {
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
    /// The constant's text, as the macro wrote it.
    pub text: String,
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
                text: text.to_string(),
            }),
            None => out.push(Planned {
                function,
                region,
                steps: Vec::new(),
                gates: Vec::new(),
                text: text.to_string(),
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
    /// The value each job call is given (the closure or async block): (job body, place).
    job_values: Vec<(DefId, Place<'tcx>)>,
    /// `tailed(head, tail)`: (the head's job body, where the branch goes, the tail's body).
    tails: Vec<(DefId, Place<'tcx>, DefId)>,
    /// `Gate::new` / `SyncGate::new`: where the gate is put.
    gates: Vec<Place<'tcx>>,
    /// `files_overlap`, `paths_overlap`, `urls_overlap`, `keys_overlap`: (result, arguments,
    /// what they compare).
    compares: Vec<(Place<'tcx>, Vec<Place<'tcx>>, Kind)>,
    /// `opener()` / `wait()` on a gate: (opens, the gate argument).
    uses: Vec<(bool, Place<'tcx>)>,
    /// `gated_by::<ON, PAIRS>()`: the marker's claims, a cross-check only.
    gated_by: Vec<(usize, usize)>,
    /// Per job: its marker's `EXITS` and `EXIT_AT`, the claims checked against `exit_marks`.
    job_exits: Vec<(DefId, bool, usize)>,
    /// `exit_at::<REGION, POS>()`: here the code replays statement `POS`'s recorded exit.
    exit_marks: Vec<(usize, usize)>,
    /// `exit_at` again, with its block: for a loop, `REGION` is the loop and `POS` the slot.
    exit_blocks: Vec<(BasicBlock, usize, usize)>,
    /// `prefix_at::<LOOP, POS>()`: (block, loop, position in the prefix).
    prefix_marks: Vec<(BasicBlock, usize, usize)>,
    /// `rest_at::<LOOP, REST>()`: (block, loop, the rest's statement count).
    rest_marks: Vec<(BasicBlock, usize, usize)>,
    /// `over_at`: (block, the prefix's body).
    overs: Vec<(BasicBlock, DefId)>,
    /// `join_all_bounded_caught`: its block.
    bounded: Vec<BasicBlock>,
}

/// What a gate's comparison compares, and what an effect's target names: a file, or a service's
/// resource (a URL, a key).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    File,
    Service,
}

/// A value a job's effect targets: exactly one of the job's captures (its upvar) or a constant,
/// or the value of one source expression evaluated on given captures and constants.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    Upvar(usize),
    Text(String),
    /// Computed in the job by the expression written at `at` (byte range in the source, outside
    /// any macro), from these upvars and constants.
    Expr {
        at: (u32, u32),
        upvars: Vec<usize>,
        texts: Vec<String>,
    },
}

/// Where a local is computed, if by a call or an operation (not a plain move): the source range
/// of the expression, outside any macro expansion (`format!(..)` as written).
fn defined_at<'tcx>(body: &Body<'tcx>, place: &Place<'tcx>) -> Option<(u32, u32)> {
    if !place.projection.is_empty() {
        return None;
    }
    let range = |span: rustc_span::Span| {
        let span = span.source_callsite();
        (span.lo().0, span.hi().0)
    };
    for data in body.basic_blocks.iter() {
        for st in &data.statements {
            if let StatementKind::Assign(assign) = &st.kind
                && assign.0 == *place
                && !matches!(
                    assign.1,
                    Rvalue::Use(..) | Rvalue::CopyForDeref(..) | Rvalue::Ref(..)
                )
            {
                return Some(range(st.source_info.span));
            }
        }
        let t = data.terminator();
        if let TerminatorKind::Call { destination, .. } = &t.kind
            && destination == place
        {
            return Some(range(t.source_info.span));
        }
    }
    None
}

/// What a target argument is, in its job's body: exactly an upvar or a constant (through moves,
/// copies, borrows and derefs), or the value of the expression that computes it.
fn target_of<'tcx>(
    tcx: TyCtxt<'tcx>,
    body: &Body<'tcx>,
    operand: &Operand<'tcx>,
    kind: Kind,
) -> Vec<(Kind, Target)> {
    let mut out = Vec::new();
    match operand {
        Operand::Constant(c) => {
            out.extend(texts(tcx, c).into_iter().map(|t| (kind, Target::Text(t))));
        }
        Operand::Copy(p) | Operand::Move(p) => {
            for r in roots(tcx, body, *p, false) {
                if let Some(k) = upvar(&r) {
                    out.push((kind, Target::Upvar(k)));
                } else if let Some(at) = defined_at(body, &r) {
                    let mut upvars: Vec<usize> =
                        roots(tcx, body, r, true).iter().filter_map(upvar).collect();
                    upvars.sort();
                    upvars.dedup();
                    let mut texts = literals(tcx, body, r, true);
                    texts.sort();
                    texts.dedup();
                    out.push((kind, Target::Expr { at, upvars, texts }));
                }
            }
            let texts = literals(tcx, body, *p, false);
            out.extend(texts.into_iter().map(|t| (kind, Target::Text(t))));
        }
        _ => {}
    }
    out
}

/// The macro's comparison of a URL or key is of `Key(&(e)).text()`: the value compared is `e`.
/// Through that wrapper, and through moves, copies, borrows and derefs, the places a compared
/// argument is.
fn compared<'tcx>(tcx: TyCtxt<'tcx>, body: &Body<'tcx>, place: Place<'tcx>) -> Vec<Place<'tcx>> {
    let mut out = Vec::new();
    let mut todo = vec![place];
    let mut seen = HashSet::new();
    while let Some(p) = todo.pop() {
        for r in roots(tcx, body, p, false) {
            if !seen.insert(r) {
                continue;
            }
            let mut unwrapped = false;
            for data in body.basic_blocks.iter() {
                if let TerminatorKind::Call {
                    func,
                    args,
                    destination,
                    ..
                } = &data.terminator().kind
                    && *destination == r
                    && let Some((callee, _)) = func.const_fn_def()
                    && tcx.crate_name(callee.krate).as_str() == "psync"
                    && tcx.item_name(callee).as_str() == "text"
                    && let Some(Operand::Copy(a) | Operand::Move(a)) = args.first().map(|a| &a.node)
                {
                    todo.push(*a);
                    unwrapped = true;
                }
                for st in &data.statements {
                    if let StatementKind::Assign(assign) = &st.kind
                        && assign.0 == r
                        && let Rvalue::Aggregate(kind, ops) = &assign.1
                        && let rustc_middle::mir::AggregateKind::Adt(adt, ..) = **kind
                        && tcx.crate_name(adt.krate).as_str() == "psync"
                        && tcx.item_name(adt).as_str() == "Key"
                        && let Some(Operand::Copy(a) | Operand::Move(a)) = ops.iter().next()
                    {
                        todo.push(*a);
                        unwrapped = true;
                    }
                }
            }
            if !unwrapped {
                out.push(r);
            }
        }
    }
    out
}

/// The values a body's effects target: for each call whose effect (from the driver's summaries,
/// in terms of the call's own arguments) has its target passed as argument `arg`, what that
/// argument is ([`target_of`]). A gate decides a target only by comparing the whole of it:
/// comparing one part of `format!("{x}{y}")` does not (x = "ab", y = "c" and x = "a", y = "bc"
/// give one file), so no part counts.
fn effect_targets<'tcx>(
    tcx: TyCtxt<'tcx>,
    body: &Body<'tcx>,
    effects: &[(BasicBlock, Vec<psync_check::Effect>)],
) -> Vec<(Kind, Target)> {
    use psync_check::Domain;
    let mut out = Vec::new();
    for (bb, effects) in effects {
        let TerminatorKind::Call { func, args, .. } = &body.basic_blocks[*bb].terminator().kind
        else {
            continue;
        };
        // Polling a future does what the call that made it does, with the whole future as its
        // "argument": built from every argument of that call, not only the target. The call
        // that made it names the target exactly, so its poll is skipped.
        if let Some((callee, _)) = func.const_fn_def()
            && matches!(tcx.item_name(callee).as_str(), "poll" | "into_future")
            && tcx.trait_of_assoc(callee).is_some_and(|t| {
                let path = tcx.def_path_str(t);
                path.ends_with("future::Future") || path.ends_with("future::IntoFuture")
            })
        {
            continue;
        }
        // `arg` is set only where the target is that argument's own value (`Effect::arg`).
        for e in effects {
            let kind = match e.domain {
                Domain::Fs => Kind::File,
                Domain::Service(_) => Kind::Service,
                _ => continue,
            };
            let Some(arg) = e.arg.and_then(|j| args.get(j)) else {
                continue;
            };
            out.extend(target_of(tcx, body, &arg.node, kind));
        }
    }
    // Redis keys and HTTP URLs: the driver has no model of either, the macro's specs do. The same
    // rules on the compiled job. A Redis key is the argument of the first `.arg(..)` (`redis::cmd(
    // "SET").arg(key)`): the `arg` call made on the very value `redis::cmd(..)` returned.
    let mut commands = Vec::new();
    let mut args_calls = Vec::new();
    for data in body.basic_blocks.iter() {
        if let TerminatorKind::Call {
            func,
            args,
            destination,
            ..
        } = &data.terminator().kind
            && let Some((callee, _)) = func.const_fn_def()
        {
            let path = tcx.def_path_str(callee);
            let name = tcx.item_name(callee);
            if path == "redis::cmd" || path.ends_with("::redis::cmd") {
                commands.push(*destination);
            } else if name.as_str() == "arg" && args.len() == 2 {
                args_calls.push(args);
            } else if name.as_str() == "request"
                && args.len() == 3
                && let ty::Adt(method, _) = args[1].node.ty(body, tcx).kind()
                && tcx.item_name(method.did()).as_str() == "Method"
            {
                // An HTTP request, as the macro's spec names it (`client.request(Method::PUT,
                // url)`: `reqwest`, `http`, any type named `Method`): the URL is the target.
                out.extend(target_of(tcx, body, &args[2].node, Kind::Service));
            }
        }
    }
    for args in args_calls {
        let (Operand::Copy(receiver) | Operand::Move(receiver)) = &args[0].node else {
            continue;
        };
        if !roots(tcx, body, *receiver, false)
            .iter()
            .any(|r| commands.contains(r))
        {
            continue;
        }
        out.extend(target_of(tcx, body, &args[1].node, Kind::Service));
    }
    out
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
                    if let ty::ConstKind::Value(v) = gargs.const_at(3).kind()
                        && let Some(exits) = v.try_to_bool()
                        && let Some(at) = usize_at(4)
                    {
                        out.job_exits.push((job, exits, at as usize));
                    }
                    if let Some(value) = places().first() {
                        out.job_values.push((job, *value));
                    }
                }
            }
            ("psync", "tailed") => {
                let head = gargs.type_at(0).walk().find_map(|g| match g.kind() {
                    ty::GenericArgKind::Type(t) => match t.kind() {
                        ty::Coroutine(d, _) => Some(*d),
                        _ => None,
                    },
                    _ => None,
                });
                if let (Some(head), Some(tail)) = (head, super::coroutine_of(gargs.type_at(1))) {
                    out.tails.push((head, *destination, tail));
                }
            }
            ("psync", "par_run") | ("core" | "std", "poll_fn") => {
                out.joins.push((bb, places()));
            }
            ("psync", "exit_at") => {
                if let (Some(r), Some(p)) = (usize_at(0), usize_at(1)) {
                    out.exit_marks.push((r as usize, p as usize));
                    out.exit_blocks.push((bb, r as usize, p as usize));
                }
            }
            ("psync", "prefix_at") => {
                if let (Some(l), Some(p)) = (usize_at(0), usize_at(1)) {
                    out.prefix_marks.push((bb, l as usize, p as usize));
                }
            }
            ("psync", "rest_at") => {
                if let (Some(l), Some(r)) = (usize_at(0), usize_at(1)) {
                    out.rest_marks.push((bb, l as usize, r as usize));
                }
            }
            ("psync", "over_at") => {
                if let Some(body) = super::coroutine_of(gargs.type_at(5)) {
                    out.overs.push((bb, body));
                }
            }
            ("psync", "join_all_bounded_caught") => out.bounded.push(bb),
            ("psync", "files_overlap" | "paths_overlap") => {
                out.compares.push((*destination, places(), Kind::File));
            }
            ("psync", "urls_overlap" | "keys_overlap") => {
                out.compares.push((*destination, places(), Kind::Service));
            }
            ("psync", "gated_by") => {
                if let (Some(on), Some(pairs)) = (usize_at(0), usize_at(1)) {
                    out.gated_by.push((on as usize, pairs as usize));
                }
            }
            ("psync", "new" | "opener" | "wait") => {
                let path = tcx.def_path_str(callee);
                if !(path.ends_with("Gate::new")
                    || path.ends_with("Gate::opener")
                    || path.ends_with("Gate::wait"))
                {
                    continue;
                }
                match name.as_str() {
                    "new" => out.gates.push(*destination),
                    opens => {
                        if let Some(gate) = places().first() {
                            out.uses.push((opens == "opener", *gate));
                        }
                    }
                }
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

    /// The block that decides whether `b` runs: its immediate dominator.
    fn idom(&self, b: BasicBlock) -> Option<BasicBlock> {
        let count = |d: usize| self.dom[d].iter().filter(|x| **x).count();
        (0..self.dom.len())
            .filter(|&d| d != b.as_usize() && self.dom[b.as_usize()][d])
            .max_by_key(|&d| count(d))
            .map(BasicBlock::from_usize)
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

/// Everything `start` flows into within `body`, through statements (never calls), and through a
/// branch on it into what the branch's targets assign.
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
            // A branch on a tracked value flows into what its targets assign: `a || b` sets
            // its result to `true` in the arm where `a` held, without reading `a` again.
            if let TerminatorKind::SwitchInt {
                discr: Operand::Copy(d) | Operand::Move(d),
                targets,
            } = &data.terminator().kind
                && tracked.iter().any(|t| within(t, d))
            {
                // Each arm runs on until it joins another path or calls: drops of
                // temporaries may come before the assignment.
                let preds = body.basic_blocks.predecessors();
                for target in targets.all_targets() {
                    let mut at = *target;
                    for _ in 0..64 {
                        let arm = &body.basic_blocks[at];
                        for st in &arm.statements {
                            if let StatementKind::Assign(assign) = &st.kind
                                && !tracked.contains(&assign.0)
                            {
                                tracked.push(assign.0);
                                changed = true;
                            }
                        }
                        let next = match &arm.terminator().kind {
                            TerminatorKind::Goto { target, .. } => *target,
                            TerminatorKind::Drop { target, .. } => *target,
                            _ => break,
                        };
                        if preds[next].len() != 1 {
                            break;
                        }
                        at = next;
                    }
                }
            }
        }
    }
    tracked
}

/// Where a value comes from, within `body`: `place` with every local replaced by what was
/// assigned to it (through copies, moves, borrows and casts; with `through_calls`, through a call
/// by its arguments),
/// until nothing more is known. Projections are kept across copies, and a borrow followed by a
/// dereference cancels.
fn roots<'tcx>(
    tcx: TyCtxt<'tcx>,
    body: &Body<'tcx>,
    place: Place<'tcx>,
    through_calls: bool,
) -> Vec<Place<'tcx>> {
    use rustc_middle::mir::ProjectionElem;
    // Definitions: of a whole local, or of an exact place.
    let mut defs: HashMap<Place<'tcx>, Vec<Place<'tcx>>> = HashMap::new();
    let mut borrows: HashMap<Place<'tcx>, Place<'tcx>> = HashMap::new();
    for data in body.basic_blocks.iter() {
        for st in &data.statements {
            let StatementKind::Assign(assign) = &st.kind else {
                continue;
            };
            let (lhs, rvalue) = &**assign;
            match rvalue {
                Rvalue::CopyForDeref(q)
                | Rvalue::Use(Operand::Copy(q) | Operand::Move(q), _)
                | Rvalue::Cast(_, Operand::Copy(q) | Operand::Move(q), _) => {
                    defs.entry(*lhs).or_default().push(*q)
                }
                Rvalue::Ref(_, _, q) | Rvalue::RawPtr(_, q) => {
                    borrows.insert(*lhs, *q);
                }
                // With `through_calls`, a value built from parts (`Key(&a)`, a `format!`
                // argument list) comes from its parts, as a call's result comes from its
                // arguments.
                Rvalue::Aggregate(_, ops) if through_calls => {
                    for o in ops.iter() {
                        if let Operand::Copy(q) | Operand::Move(q) = o {
                            defs.entry(*lhs).or_default().push(*q);
                        }
                    }
                }
                _ => {}
            }
        }
        if through_calls
            && let TerminatorKind::Call {
                args, destination, ..
            } = &data.terminator().kind
        {
            for a in args.iter() {
                if let Operand::Copy(q) | Operand::Move(q) = &a.node {
                    defs.entry(*destination).or_default().push(*q);
                }
            }
        }
    }
    let mut out = Vec::new();
    let mut todo = vec![place];
    let mut seen: HashSet<Place<'tcx>> = HashSet::new();
    while let Some(p) = todo.pop() {
        if !seen.insert(p) || seen.len() > 10_000 {
            continue;
        }
        if let Some(sources) = defs.get(&p) {
            todo.extend(sources.iter().copied());
            continue;
        }
        // A place assigned a borrow itself (`_14.0 = &dir`, a field set on its own).
        if !p.projection.is_empty()
            && let Some(q) = borrows.get(&p)
        {
            todo.push(*q);
            continue;
        }
        let base = Place::from(p.local);
        let rest = &p.projection[..];
        if let Some(q) = borrows.get(&base) {
            match rest {
                // `*(&q)` is `q`.
                [ProjectionElem::Deref, tail @ ..] => {
                    todo.push(q.project_deeper(tail, tcx));
                    continue;
                }
                // A reference stands for what it borrows, and so does a part of it (MIR
                // projects a field straight off `&dir` in a `format!` argument list).
                _ => {
                    todo.push(*q);
                    continue;
                }
            }
        }
        if !rest.is_empty()
            && let Some(sources) = defs.get(&base)
        {
            todo.extend(sources.iter().map(|q| q.project_deeper(rest, tcx)));
            continue;
        }
        out.push(p);
    }
    out
}

/// The upvar a place in a closure's or async block's own body reads: the first field after a
/// dereference of the body's first argument (`(*_1).k` in a closure, `(*(_1.0)).k` in a
/// coroutine).
fn upvar(place: &Place<'_>) -> Option<usize> {
    use rustc_middle::mir::ProjectionElem;
    if place.local.as_usize() != 1 {
        return None;
    }
    let mut deref = false;
    for elem in place.projection.iter() {
        match elem {
            ProjectionElem::Deref => deref = true,
            ProjectionElem::Field(f, _) if deref => return Some(f.as_usize()),
            _ => {}
        }
    }
    None
}

/// The constants a value is built from: what each root (through calls) was assigned, when that
/// is a constant. A literal target (`"a.json"`) reaches the gate this way, not through a capture.
fn literals<'tcx>(
    tcx: TyCtxt<'tcx>,
    body: &Body<'tcx>,
    place: Place<'tcx>,
    through_calls: bool,
) -> Vec<String> {
    let roots = roots(tcx, body, place, through_calls);
    let mut out = Vec::new();
    for data in body.basic_blocks.iter() {
        for st in &data.statements {
            if let StatementKind::Assign(assign) = &st.kind
                && let (lhs, Rvalue::Use(Operand::Constant(c), _)) = &**assign
                && roots.contains(lhs)
            {
                out.extend(texts(tcx, c));
            }
        }
    }
    out
}

/// A constant as text; a promoted constant (`&"a.json"`, lifted out of the body) as the
/// constants its own body is built from.
fn texts(tcx: TyCtxt<'_>, c: &rustc_middle::mir::ConstOperand<'_>) -> Vec<String> {
    if let rustc_middle::mir::Const::Unevaluated(uv, _) = c.const_
        && let Some(promoted) = uv.promoted
    {
        let body = &tcx.promoted_mir(uv.def)[promoted];
        return constants(tcx, body).into_iter().collect();
    }
    vec![format!("{c:?}")]
}

/// Every constant a body uses, as text.
fn constants(tcx: TyCtxt<'_>, body: &Body<'_>) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut add = |o: &Operand<'_>| {
        if let Operand::Constant(c) = o {
            out.extend(texts(tcx, c));
        }
    };
    for data in body.basic_blocks.iter() {
        for st in &data.statements {
            if let StatementKind::Assign(assign) = &st.kind {
                match &assign.1 {
                    Rvalue::Use(o, _) | Rvalue::Cast(_, o, _) | Rvalue::Repeat(o, _) => add(o),
                    Rvalue::Aggregate(_, ops) => ops.iter().for_each(&mut add),
                    _ => {}
                }
            }
        }
        if let TerminatorKind::Call { args, .. } = &data.terminator().kind {
            args.iter().for_each(|a| add(&a.node));
        }
    }
    out
}

/// What a job's value captures, in the host: per upvar, where its value comes from.
fn captures<'tcx>(
    tcx: TyCtxt<'tcx>,
    body: &Body<'tcx>,
    value: Place<'tcx>,
) -> Option<Vec<Vec<Place<'tcx>>>> {
    // Follow moves back to the aggregate that built the value.
    let mut at = value;
    for _ in 0..64 {
        let mut next = None;
        for data in body.basic_blocks.iter() {
            for st in &data.statements {
                let StatementKind::Assign(assign) = &st.kind else {
                    continue;
                };
                let (lhs, rvalue) = &**assign;
                if *lhs != at {
                    continue;
                }
                match rvalue {
                    Rvalue::Aggregate(_, ops) => {
                        return Some(
                            ops.iter()
                                .map(|o| match o {
                                    Operand::Copy(q) | Operand::Move(q) => {
                                        roots(tcx, body, *q, false)
                                    }
                                    _ => Vec::new(),
                                })
                                .collect(),
                        );
                    }
                    Rvalue::Use(Operand::Copy(q) | Operand::Move(q), _) => next = Some(*q),
                    _ => {}
                }
            }
        }
        at = next?;
    }
    None
}

/// A region whose compiled schedule is not its plan, or could not be recovered.
pub struct Mismatch {
    pub function: DefId,
    pub region: usize,
    pub why: String,
}

/// Recover every planned region's schedule and compare it with its plan.
/// Returns the plans the compiled code runs, and the regions where it does not.
/// What each call in a body does, by block, in terms of the call's own arguments.
pub type CallEffects = Vec<(BasicBlock, Vec<psync_check::Effect>)>;

pub fn validate<'tcx, 'p>(
    tcx: TyCtxt<'tcx>,
    planned: &'p [Planned],
    effects_of: &mut dyn FnMut(DefId) -> CallEffects,
) -> (Vec<&'p Planned>, Vec<Mismatch>) {
    let mut functions: Vec<DefId> = Vec::new();
    for p in planned {
        if !functions.contains(&p.function) {
            functions.push(p.function);
        }
    }
    let mut matched = Vec::new();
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
        let effects: HashMap<DefId, CallEffects> =
            bodies.iter().map(|&d| (d, effects_of(d))).collect();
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
            let mut planned_gates = plan.gates.clone();
            planned_gates.sort();
            match recover(tcx, r, &found, &effects) {
                Ok((steps, _)) if steps != plan.steps => mismatches.push(fail(format!(
                    "the compiled code runs {} but the plan is {}",
                    show(&steps),
                    show(&plan.steps)
                ))),
                Ok((_, gates)) if gates != planned_gates => mismatches.push(fail(format!(
                    "the compiled code gates {} but the plan gates {}",
                    show_gates(&gates),
                    show_gates(&planned_gates)
                ))),
                Ok(_) => matched.push(plan),
                Err(why) => mismatches.push(fail(why)),
            }
        }
    }
    (matched, mismatches)
}

/// A prefetched loop's plan as the macro embedded it (`__PSYNC_LOOP_<id>`):
/// `loop prefix P rest R exits E`, `E` the prefix statements that can exit (`0,2` or `none`).
pub struct PlannedLoop {
    pub function: DefId,
    pub id: usize,
    pub prefix: usize,
    pub rest: usize,
    pub exits: Vec<usize>,
    pub text: String,
}

/// Every `__PSYNC_LOOP_<id>` constant of the crate (one that does not parse has `prefix = 0`,
/// which no loop validates against).
pub fn loop_plans(tcx: TyCtxt<'_>) -> Vec<PlannedLoop> {
    let mut out = Vec::new();
    for owner in tcx.hir_body_owners() {
        if tcx.def_kind(owner) != DefKind::Const {
            continue;
        }
        let Some(name) = tcx.opt_item_name(owner.to_def_id()) else {
            continue;
        };
        let Some(id) = name
            .as_str()
            .strip_prefix("__PSYNC_LOOP_")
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
        let (prefix, rest, exits) = parse_loop_plan(text.as_str()).unwrap_or((0, 0, Vec::new()));
        out.push(PlannedLoop {
            function: tcx.typeck_root_def_id(tcx.parent(owner.to_def_id())),
            id,
            prefix,
            rest,
            exits,
            text: text.to_string(),
        });
    }
    out
}

/// `loop prefix P rest R exits E`, then ` streamed` for a loop whose rests are streamed (they
/// run as their prefixes finish; the order checks here are the same), and ` streamed par` when
/// the ready rests also run together on threads.
fn parse_loop_plan(text: &str) -> Option<(usize, usize, Vec<usize>)> {
    let words: Vec<&str> = text.split(' ').collect();
    match words[..] {
        ["loop", "prefix", p, "rest", r, "exits", e]
        | ["loop", "prefix", p, "rest", r, "exits", e, "streamed"]
        | [
            "loop",
            "prefix",
            p,
            "rest",
            r,
            "exits",
            e,
            "streamed",
            "par",
        ] => {
            let exits = match e {
                "none" => Vec::new(),
                e => e
                    .split(',')
                    .map(|x| x.parse().ok())
                    .collect::<Option<Vec<usize>>>()?,
            };
            Some((p.parse().ok()?, r.parse().ok()?, exits))
        }
        _ => None,
    }
}

/// P5 for prefetched loops: the compiled code runs each loop's plan.
/// - Each item's prefix is the body `over_at` wraps, and it runs exactly the plan's prefix
///   statements `0..P`, in order (dominance in that body).
/// - In the host, `over_at` comes before the bounded join, and the join before the rest.
/// - The rest starts once per item (`rest_at`), with the plan's statement count.
/// - Each prefix statement in `E` is replayed (`exit_at::<id, slot>`) under a guard that comes
///   after the join and decides the item's rest too, and never after the rest starts; no other
///   prefix statement is replayed as an exit.
///
/// Premises left, printed with the certificate: the join's futures are `over_at`'s body applied
/// to each item in order (they flow through `map` and `collect`, calls this does not follow),
/// and the rest's statements follow `rest_at` as written.
pub fn validate_loops<'tcx, 'p>(
    tcx: TyCtxt<'tcx>,
    planned: &'p [PlannedLoop],
) -> (Vec<&'p PlannedLoop>, Vec<Mismatch>) {
    let mut matched = Vec::new();
    let mut mismatches = Vec::new();
    let mut found: HashMap<DefId, HashMap<DefId, Calls<'tcx>>> = HashMap::new();
    for plan in planned {
        let function = plan.function;
        let calls = found.entry(function).or_insert_with(|| {
            tcx.hir_body_owners()
                .map(LocalDefId::to_def_id)
                .filter(|d| tcx.typeck_root_def_id(*d) == function && tcx.is_mir_available(*d))
                .filter(|d| !matches!(tcx.def_kind(*d), DefKind::Const))
                .map(|d| (d, calls(tcx, tcx.optimized_mir(d))))
                .collect()
        });
        match recover_loop(tcx, plan, calls) {
            Ok(()) => matched.push(plan),
            Err(why) => mismatches.push(Mismatch {
                function,
                region: plan.id,
                why: format!("prefetched loop: {why}"),
            }),
        }
    }
    (matched, mismatches)
}

/// `inner` is `outer` or a closure or coroutine within it (an async closure's body is a
/// coroutine inside the closure `over_at` is given).
fn encloses(tcx: TyCtxt<'_>, outer: DefId, mut inner: DefId) -> bool {
    loop {
        if inner == outer {
            return true;
        }
        if !matches!(tcx.def_kind(inner), DefKind::Closure) {
            return false;
        }
        inner = tcx.parent(inner);
    }
}

fn recover_loop<'tcx>(
    tcx: TyCtxt<'tcx>,
    plan: &PlannedLoop,
    found: &HashMap<DefId, Calls<'tcx>>,
) -> Result<(), String> {
    let id = plan.id;
    if plan.prefix == 0 {
        return Err(format!("its embedded plan `{}` does not parse", plan.text));
    }
    // The prefix: the one body that names the loop's prefix statements.
    let prefix_bodies: Vec<DefId> = found
        .iter()
        .filter(|(_, c)| c.prefix_marks.iter().any(|(_, l, _)| *l == id))
        .map(|(d, _)| *d)
        .collect();
    let body = match prefix_bodies[..] {
        [b] => b,
        [] => return Err("none of its prefix statements is in the compiled code".into()),
        _ => return Err("its prefix statements are spread over several bodies".into()),
    };
    let marks: Vec<(BasicBlock, usize)> = found[&body]
        .prefix_marks
        .iter()
        .filter(|(_, l, _)| *l == id)
        .map(|(b, _, p)| (*b, *p))
        .collect();
    let order = Order::new(tcx, body, tcx.optimized_mir(body));
    let blocks: Vec<BasicBlock> = marks.iter().map(|(b, _)| *b).collect();
    let sorted = order
        .sort(&blocks)
        .ok_or("its prefix statements are not straight-line code")?;
    let runs: Vec<usize> = sorted
        .iter()
        .map(|b| marks.iter().find(|(x, _)| x == b).unwrap().1)
        .collect();
    if runs != (0..plan.prefix).collect::<Vec<_>>() {
        return Err(format!(
            "each item's prefix runs statements {runs:?} but the plan's prefix is 0..{}",
            plan.prefix
        ));
    }
    // The host: the one body whose `over_at` wraps that prefix.
    let hosts: Vec<(DefId, BasicBlock)> = found
        .iter()
        .flat_map(|(d, c)| {
            c.overs
                .iter()
                .filter(|(_, b)| encloses(tcx, *b, body))
                .map(move |(bb, _)| (*d, *bb))
        })
        .collect();
    let (host, over) = match hosts[..] {
        [h] => h,
        [] => {
            return Err("no `over_at` wraps its prefix: the items' prefixes are not joined".into());
        }
        _ => return Err("its prefix is wrapped more than once".into()),
    };
    let calls = &found[&host];
    let order = Order::new(tcx, host, tcx.optimized_mir(host));
    let rests: Vec<(BasicBlock, usize)> = calls
        .rest_marks
        .iter()
        .filter(|(_, l, _)| *l == id)
        .map(|(b, _, n)| (*b, *n))
        .collect();
    let rest = match rests[..] {
        [(bb, n)] if n == plan.rest => bb,
        [(_, n)] => {
            return Err(format!(
                "its rest runs {n} statement(s) but the plan's rest has {}",
                plan.rest
            ));
        }
        [] => return Err("its rest is not in the compiled code beside the join".into()),
        _ => return Err("its rest starts more than once".into()),
    };
    let join = calls
        .bounded
        .iter()
        .copied()
        .find(|j| order.before(over, *j) && order.before(*j, rest))
        .ok_or("no bounded join of the prefixes comes between `over_at` and the rest")?;
    for &slot in &plan.exits {
        let replays: Vec<BasicBlock> = calls
            .exit_blocks
            .iter()
            .filter(|(_, l, s)| *l == id && *s == slot)
            .map(|(b, ..)| *b)
            .collect();
        if replays.is_empty() {
            return Err(format!("exit {slot} of the prefix is never replayed"));
        }
        for e in replays {
            // The guard: the nearest block that decides both the replay and the rest.
            let mut guard = e;
            while !order.before(guard, rest) {
                guard = order.idom(guard).ok_or("an exit's replay has no guard")?;
            }
            if !order.before(join, guard) {
                return Err(format!(
                    "exit {slot} of the prefix is replayed before the join"
                ));
            }
            if order.before(rest, e) {
                return Err(format!(
                    "exit {slot} of the prefix is replayed after the item's rest starts"
                ));
            }
        }
    }
    if let Some((_, _, slot)) = calls
        .exit_blocks
        .iter()
        .find(|(_, l, s)| *l == id && !plan.exits.contains(s))
    {
        return Err(format!(
            "prefix statement {slot} is replayed as an exit, but the plan says it cannot exit"
        ));
    }
    Ok(())
}

/// Gates as the plan writes them: `waits<on:pairs`.
fn show_gates(gates: &[Gate]) -> String {
    if gates.is_empty() {
        return "nothing".into();
    }
    gates
        .iter()
        .map(|(w, o, n)| format!("{w}<{o}:{n}"))
        .collect::<Vec<_>>()
        .join(",")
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
    effects: &HashMap<DefId, CallEffects>,
) -> Result<(Vec<Step>, Vec<Gate>), String> {
    // A body's statements of the region, in the order its code runs them.
    let body_stmts = |job: DefId| -> Result<Vec<usize>, String> {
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
    // A chain the macro split at its last await (`tailed`): its head's job body, and its tail's.
    let tail_of: HashMap<DefId, DefId> = found
        .values()
        .flat_map(|c| c.tails.iter().map(|(h, _, t)| (*h, *t)))
        .collect();
    // A job of the region: its statements are its body's, then its tail's.
    let job_stmts = |job: DefId| -> Result<Vec<usize>, String> {
        let mut stmts = body_stmts(job)?;
        if let Some(tail) = tail_of.get(&job) {
            stmts.extend(body_stmts(*tail)?);
        }
        Ok(stmts)
    };
    let names_region = |body: DefId| {
        found
            .get(&body)
            .is_some_and(|c| c.stmts.iter().any(|(_, region, _)| *region == r))
    };
    let is_region_job =
        |job: DefId| names_region(job) || tail_of.get(&job).is_some_and(|t| names_region(*t));
    // The region's jobs, and their tails: none of them is the host.
    let job_bodies: HashSet<DefId> = found
        .values()
        .flat_map(|c| c.jobs.iter().map(|(_, _, j)| *j))
        .filter(|j| is_region_job(*j))
        .flat_map(|j| std::iter::once(j).chain(tail_of.get(&j).copied()))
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
    // EXITS, from the code: a job can end the function early exactly when the host replays a
    // recorded exit of one of its own statements (`exit_at`), and the first such statement is
    // EXIT_AT. A `?` in a job is not enough: a hoisted guard records its `?` and the host replays
    // it at a later statement, not the guard's.
    let replayed: Vec<usize> = calls
        .exit_marks
        .iter()
        .filter(|(region, _)| *region == r)
        .map(|(_, pos)| *pos)
        .collect();
    for (job, exits, exit_at) in calls
        .job_exits
        .iter()
        .filter(|(j, ..)| job_bodies.contains(j))
    {
        let stmts = job_stmts(*job)?;
        let first = stmts.iter().copied().find(|p| replayed.contains(p));
        let derived = (first.is_some(), first.unwrap_or(0));
        if derived != (*exits, *exit_at) {
            let start = stmts.first().copied().unwrap_or(0);
            let says = |(e, a): (bool, usize)| match e {
                true => format!("it can exit early, first at statement {a}"),
                false => "it cannot exit early".to_string(),
            };
            return Err(format!(
                "the job of statement {start}: the compiled code says {}, but its marker says {}",
                says(derived),
                says((*exits, *exit_at))
            ));
        }
    }
    let body = tcx.optimized_mir(host);
    let order = Order::new(tcx, host, body);
    // Each job's join: where its value flows.
    let mut join_of: BTreeMap<BasicBlock, Vec<(BasicBlock, DefId)>> = BTreeMap::new();
    for (bb, dest, job) in calls.jobs.iter().filter(|(_, _, j)| job_bodies.contains(j)) {
        // A split chain's future goes into `tailed`, and the branch `tailed` returns to the join.
        let mut tracked = flows(body, *dest);
        for (_, branch, _) in calls.tails.iter().filter(|(h, _, _)| h == job) {
            tracked.extend(flows(body, *branch));
        }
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
    let gates = recover_gates(tcx, host, calls, &job_bodies, found, effects, &job_stmts)?;
    Ok((steps, gates))
}

/// The region's gates, from what the code compares: for each gate the host creates, the job that
/// opens it and each job that waits on it, and the number of comparisons whose result the waiter
/// reads and whose arguments are, one each, what the opener's and the waiter's effects target
/// (an exact target of an effect of the comparison's kind: [`effect_targets`]). A value a job
/// captures but never targets does not count, nor does a constant in its body that no effect
/// targets.
#[allow(clippy::too_many_arguments)]
fn recover_gates<'tcx>(
    tcx: TyCtxt<'tcx>,
    host: DefId,
    calls: &Calls<'tcx>,
    job_bodies: &HashSet<DefId>,
    found: &HashMap<DefId, Calls<'tcx>>,
    effects: &HashMap<DefId, CallEffects>,
    job_stmts: &dyn Fn(DefId) -> Result<Vec<usize>, String>,
) -> Result<Vec<(usize, usize, usize)>, String> {
    let body = tcx.optimized_mir(host);
    // Per job of the region: what each upvar holds, and which upvars it opens or waits on.
    struct Job<'tcx> {
        id: DefId,
        captures: Vec<Vec<Place<'tcx>>>,
        targets: Vec<(Kind, Target)>,
        opens: Vec<usize>,
        waits: Vec<usize>,
    }
    let mut jobs: Vec<Job<'tcx>> = Vec::new();
    for (id, value) in calls
        .job_values
        .iter()
        .filter(|(j, _)| job_bodies.contains(j))
    {
        let captures = captures(tcx, body, *value).ok_or("a job's captures cannot be recovered")?;
        let job_body = tcx.optimized_mir(*id);
        let uses = &found[id].uses;
        let upvars = |opens: bool| -> Vec<usize> {
            uses.iter()
                .filter(|(o, _)| *o == opens)
                .flat_map(|(_, g)| roots(tcx, job_body, *g, false))
                .filter_map(|p| upvar(&p))
                .collect()
        };
        jobs.push(Job {
            id: *id,
            opens: upvars(true),
            waits: upvars(false),
            targets: effect_targets(tcx, job_body, effects.get(id).map_or(&[][..], |e| &e[..])),
            captures,
        });
    }
    let holds = |job: &Job<'tcx>, k: usize, place: &Place<'tcx>| {
        job.captures
            .get(k)
            .is_some_and(|roots| roots.iter().any(|r| within(place, r) || within(r, place)))
    };
    let captured = |job: &Job<'tcx>, place: &Place<'tcx>| {
        (0..job.captures.len()).any(|k| holds(job, k, place))
    };
    let mut out = Vec::new();
    for gate in &calls.gates {
        // The gate as captures name it.
        let gate = &roots(tcx, body, *gate, false)[..];
        let holds_gate = |j: &Job<'tcx>, k: usize| gate.iter().any(|g| holds(j, k, g));
        let openers: Vec<&Job<'tcx>> = jobs
            .iter()
            .filter(|j| j.opens.iter().any(|&k| holds_gate(j, k)))
            .collect();
        let waiters: Vec<&Job<'tcx>> = jobs
            .iter()
            .filter(|j| j.waits.iter().any(|&k| holds_gate(j, k)))
            .collect();
        if waiters.is_empty() {
            continue;
        }
        let [opener] = openers[..] else {
            return Err(format!("a gate has {} openers, not one", openers.len()));
        };
        let on = job_stmts(opener.id)?[0];
        for waiter in waiters {
            let pairs = calls
                .compares
                .iter()
                .filter(|(result, args, kind)| {
                    let read = flows(body, *result)
                        .iter()
                        .flat_map(|f| roots(tcx, body, *f, false))
                        .any(|f| captured(waiter, &f));
                    // One side's argument: the whole of what that job's effect targets. Either the
                    // same value (the job's capture of it, or the same constant), or the same
                    // expression (the macro copies the target's tokens into the comparison) on
                    // the same captures and constants.
                    let from = |job: &Job<'tcx>, a: &Place<'tcx>| {
                        compared(tcx, body, *a).iter().any(|r| {
                            let texts_here = literals(tcx, body, *r, false);
                            let expr = defined_at(body, r).map(|at| {
                                let mut upvars: Vec<usize> = roots(tcx, body, *r, true)
                                    .iter()
                                    .flat_map(|x| {
                                        (0..job.captures.len()).filter(|&k| holds(job, k, x))
                                    })
                                    .collect();
                                upvars.sort();
                                upvars.dedup();
                                let mut texts = literals(tcx, body, *r, true);
                                texts.sort();
                                texts.dedup();
                                (at, upvars, texts)
                            });
                            job.targets
                                .iter()
                                .filter(|(k, _)| k == kind)
                                .any(|(_, t)| match t {
                                    Target::Upvar(k) => holds(job, *k, r),
                                    Target::Text(x) => texts_here.contains(x),
                                    Target::Expr { at, upvars, texts } => {
                                        expr.as_ref().is_some_and(|(a, u, x)| {
                                            a == at && u == upvars && x == texts
                                        })
                                    }
                                })
                        })
                    };
                    read && match &args[..] {
                        [a, b] => {
                            from(opener, a) && from(waiter, b) || from(waiter, a) && from(opener, b)
                        }
                        _ => false,
                    }
                })
                .count();
            let waits = job_stmts(waiter.id)?[0];
            // The marker must say the same; it is a cross-check, never the source.
            let marked = &found[&waiter.id].gated_by;
            if !marked.contains(&(on, pairs)) {
                return Err(format!(
                    "the gate of statement {waits} on {on} compares {pairs} pair(s), but its marker \
                     says {marked:?}"
                ));
            }
            out.push((waits, on, pairs));
        }
    }
    out.sort();
    Ok(out)
}
