//! Effect summaries from MIR, and the checks of `#[psync::graph]` rewrites.

use psync_check::{
    Access, CallFact, CrateFindings, CrateSummaries, Domain, Effect, Finding, FnSummary, Resolved,
    Severity, Via, conflict, env, files_may_alias,
};
use rustc_hir::def::DefKind;
use rustc_hir::def_id::{DefId, LOCAL_CRATE, LocalDefId};
use rustc_middle::mir::{self, AggregateKind, Operand, Rvalue, StatementKind, TerminatorKind};
use rustc_middle::ty::{
    self, GenericArgs, Instance, InstanceKind, Ty, TyCtxt, TypeVisitableExt, TypingEnv,
};
use rustc_span::Span;
use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

#[path = "validate.rs"]
mod validate;

/// The label of each value a switch compares against (`None`: its `otherwise` edge).
type Labels<'a> = Box<dyn Fn(Option<u128>) -> String + 'a>;

/// An effect inside one body, with the span of the call in that body that leads to it.
#[derive(Clone, Debug)]
pub struct Located {
    pub effect: Effect,
    pub span: Span,
}

#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub effects: Vec<Located>,
    pub opaque: Vec<String>,
    /// May panic explicitly in the user's code.
    pub panics: bool,
    /// Trait methods reached through `dyn` or unresolved generics (keys), for the link step.
    pub deferred: Vec<String>,
}

impl Summary {
    /// Grows whenever an absorb adds anything (effects, opaque callees, panics, deferred calls).
    fn size(&self) -> (usize, usize, bool, usize) {
        (
            self.effects.len(),
            self.opaque.len(),
            self.panics,
            self.deferred.len(),
        )
    }

    /// Add a callee's summary. `srcs` says what the call passes as each parameter; without it
    /// (or for a parameter it cannot follow) an effect on a parameter is on anything.
    fn absorb(
        &mut self,
        other: &Summary,
        span: Span,
        via: Option<&Arc<str>>,
        srcs: Option<&[Src]>,
        idents: Option<&[Ident]>,
    ) {
        for l in &other.effects {
            let Some(mut effect) = at_call(&l.effect, srcs, idents) else {
                continue;
            };
            if let Some(v) = via {
                effect.via.push_front(v.clone());
            }
            self.add(effect, span);
        }
        self.opaque.extend(other.opaque.iter().cloned());
        self.panics |= other.panics;
        for d in &other.deferred {
            if !self.deferred.contains(d) {
                self.deferred.push(d.clone());
            }
        }
    }

    fn add(&mut self, effect: Effect, span: Span) {
        let same = |l: &Located| {
            l.effect.domain == effect.domain
                && l.effect.access == effect.access
                && l.effect.target == effect.target
                && l.effect.arg == effect.arg
        };
        if !self.effects.iter().any(same) {
            self.effects.push(Located { effect, span });
        }
    }
}

/// What a call passes as one argument, followed back through the caller's body.
#[derive(Clone, Debug, PartialEq)]
pub enum Src {
    /// The caller's own parameter, unchanged.
    Param(usize),
    /// A string constant.
    Const(String),
    Unknown,
}

/// Where the object behind a pointer lives, for hidden state ([`Domain::State`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Ident {
    /// A `static` or `thread_local!` (path, and whether it is `#[psync::observed]`).
    Static(String, bool),
    /// Behind the body's parameter (or a closure's or coroutine's capture) `k`.
    Param(usize),
    /// Inside a value this body owns: no other statement can reach it.
    Fresh,
    /// Anything.
    Unknown,
}

/// `effect` as seen by a caller that passes `srcs`: an effect on parameter `j` becomes one on
/// what the call passes there. The state behind parameter `j` becomes the state behind what the
/// call passes there (`idents`): a static, the caller's own parameter, nothing (an object the
/// caller owns), or any state. `None`: the effect does not reach the caller.
fn at_call(effect: &Effect, srcs: Option<&[Src]>, idents: Option<&[Ident]>) -> Option<Effect> {
    let mut e = effect.clone();
    e.passed = false;
    if matches!(&e.domain, Domain::State(s) if s.is_empty()) {
        if let Some(j) = e.arg.take() {
            match idents.and_then(|i| i.get(j)) {
                Some(Ident::Param(k)) => e.arg = Some(*k),
                Some(Ident::Static(p, observed)) => {
                    e.domain = if *observed {
                        Domain::Observed(p.clone())
                    } else {
                        Domain::State(p.clone())
                    }
                }
                Some(Ident::Fresh) => return None,
                Some(Ident::Unknown) => {}
                None => {
                    if let Some(Src::Param(k)) = srcs.and_then(|s| s.get(j)) {
                        e.arg = Some(*k);
                    }
                }
            }
        }
        return Some(e);
    }
    if let Some(j) = e.arg.take() {
        match srcs.and_then(|s| s.get(j)) {
            Some(Src::Param(k)) => {
                e.arg = Some(*k);
                e.passed = true;
            }
            Some(Src::Const(c)) => {
                e.target = Some(c.clone());
                e.passed = true;
            }
            _ => {}
        }
    }
    Some(e)
}

/// Standard-library conversions that keep the path or string they are given
/// (`<PathBuf as Deref>::deref`, `AsRef::<Path>::as_ref`, `Path::to_path_buf`).
const SAME_VALUE: &[&str] = &[
    "as_ref",
    "deref",
    "borrow",
    "as_path",
    "as_os_str",
    "as_str",
    "to_path_buf",
    "to_owned",
    "to_string",
    "clone",
    "into",
    "from",
];

/// Where a value lives in a body: a local, or, in a closure or coroutine, one of its captured
/// values (upvar `k`) or a slot of a suspended coroutine's state (variant, field), where locals
/// live across an `await`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Root {
    Local(mir::Local),
    Upvar(usize),
    Slot(usize, usize),
}

/// What the values of one body hold, as [`Src`]s.
///
/// In a function, `Param(k)` is its parameter `k`. In a closure or coroutine, it is the captured
/// value `k`, which is what the body that creates it passes ([`Analyzer::local`] records the
/// captures as the edge's sources); its own parameters (the closure or `Pin<&mut Self>`, the
/// context, a closure's arguments) are unknown.
///
/// A parameter or capture is followed only if it is never assigned or borrowed mutably. A local
/// or slot is followed only if it is assigned once, from a copy, move or shared borrow of a
/// followed value (through `*`), a string constant, or a [`SAME_VALUE`] call of the standard
/// library on one. Everything else is `Unknown`.
struct Held {
    srcs: HashMap<Root, Src>,
    /// The local function whose call produced the value (a future returned by an `async fn`),
    /// followed through moves, borrows, `into_future` and `Pin::new_unchecked`.
    origin: HashMap<Root, DefId>,
    /// Locals that hold the closure or coroutine itself (`_7 = copy (_1.0)` of `Pin<&mut _>`).
    selves: HashSet<mir::Local>,
    nested: bool,
    coroutine: bool,
}

impl Held {
    fn new<'tcx>(
        tcx: TyCtxt<'tcx>,
        def_id: DefId,
        body: &mir::Body<'tcx>,
        constant: impl Fn(&Operand<'tcx>) -> Option<String>,
    ) -> Self {
        #[derive(Clone)]
        enum Def {
            Alias(Root),
            Const(String),
            Other,
        }
        let mut held = Held {
            srcs: HashMap::new(),
            origin: HashMap::new(),
            selves: HashSet::new(),
            nested: tcx.is_closure_like(def_id),
            coroutine: tcx.is_coroutine(def_id),
        };
        // The locals that hold the coroutine: copies of `_1.0` (the pointer in the `Pin`).
        if held.coroutine {
            for data in body.basic_blocks.iter() {
                for stmt in &data.statements {
                    if let StatementKind::Assign(a) = &stmt.kind
                        && let (place, Rvalue::Use(Operand::Copy(p) | Operand::Move(p), _)) = &**a
                        && place.projection.is_empty()
                        && p.local.as_usize() == 1
                        && matches!(p.projection[..], [mir::ProjectionElem::Field(f, _)] if f.as_usize() == 0)
                    {
                        held.selves.insert(place.local);
                    }
                }
            }
        }
        let mut defs: HashMap<Root, Vec<Def>> = HashMap::new();
        let mut tainted: HashSet<Root> = HashSet::new();
        #[derive(Clone, Copy)]
        enum From {
            Root(Root),
            Call(DefId),
            Other,
        }
        let mut froms: HashMap<Root, Vec<From>> = HashMap::new();
        let of_place = |p: &mir::Place<'tcx>| held.root(p).map_or(Def::Other, Def::Alias);
        let of_operand = |op: &Operand<'tcx>| match op {
            Operand::Copy(p) | Operand::Move(p) => of_place(p),
            c => constant(c).map_or(Def::Other, Def::Const),
        };
        // An assignment to a whole local or slot defines it; to anything else (a field, through
        // a pointer, a capture) it changes what the root holds.
        let assign = |place: &mir::Place<'tcx>,
                      def: Def,
                      defs: &mut HashMap<Root, Vec<Def>>,
                      tainted: &mut HashSet<Root>| {
            match held.target_root(place) {
                Some(r @ (Root::Local(_) | Root::Slot(..))) => defs.entry(r).or_default().push(def),
                Some(r) => {
                    tainted.insert(r);
                }
                None => {
                    tainted.insert(held.base(place));
                }
            }
        };
        for data in body.basic_blocks.iter() {
            for stmt in &data.statements {
                match &stmt.kind {
                    StatementKind::Assign(a) => {
                        let (place, rv) = &**a;
                        let def = match rv {
                            Rvalue::Use(op, _) => of_operand(op),
                            Rvalue::CopyForDeref(p) => of_place(p),
                            Rvalue::Ref(
                                _,
                                mir::BorrowKind::Shared | mir::BorrowKind::Fake(_),
                                p,
                            ) => of_place(p),
                            _ => Def::Other,
                        };
                        if let Rvalue::Ref(_, mir::BorrowKind::Mut { .. }, p)
                        | Rvalue::RawPtr(mir::RawPtrKind::Mut, p) = rv
                        {
                            tainted.insert(held.root(p).unwrap_or_else(|| held.base(p)));
                        }
                        assign(place, def, &mut defs, &mut tainted);
                        if let Some(r) = held.target_root(place) {
                            let from = match rv {
                                Rvalue::Use(Operand::Copy(p) | Operand::Move(p), _)
                                | Rvalue::CopyForDeref(p)
                                | Rvalue::Ref(_, _, p) => {
                                    held.root(p).map_or(From::Other, From::Root)
                                }
                                _ => From::Other,
                            };
                            froms.entry(r).or_default().push(from);
                        }
                    }
                    StatementKind::SetDiscriminant { place, .. } => {
                        // The coroutine's own state change is not a change of its values.
                        if !held.selves.contains(&place.local) {
                            tainted.insert(held.base(place));
                        }
                    }
                    _ => {}
                }
            }
            if let TerminatorKind::Call {
                func,
                args,
                destination,
                ..
            } = &data.terminator().kind
            {
                let same = func.const_fn_def().is_some_and(|(callee, _)| {
                    matches!(
                        tcx.crate_name(callee.krate).as_str(),
                        "std" | "core" | "alloc"
                    ) && tcx
                        .opt_item_name(callee)
                        .is_some_and(|n| SAME_VALUE.contains(&n.as_str()))
                });
                let def = match args.first() {
                    Some(a) if same && args.len() == 1 => of_operand(&a.node),
                    _ => Def::Other,
                };
                assign(destination, def, &mut defs, &mut tainted);
                if let Some(r) = held.target_root(destination) {
                    let from = match func.const_fn_def() {
                        Some((callee, _)) if callee.is_local() => From::Call(callee),
                        Some((callee, _))
                            if matches!(tcx.crate_name(callee.krate).as_str(), "core" | "std")
                                && tcx.opt_item_name(callee).is_some_and(|n| {
                                    matches!(n.as_str(), "into_future" | "new_unchecked" | "new")
                                })
                                && args.len() == 1 =>
                        {
                            match &args[0].node {
                                Operand::Copy(p) | Operand::Move(p) => {
                                    held.root(p).map_or(From::Other, From::Root)
                                }
                                _ => From::Other,
                            }
                        }
                        _ => From::Other,
                    };
                    froms.entry(r).or_default().push(from);
                }
            }
        }
        let arg_count = body.arg_count;
        let nested = held.nested;
        let resolve = |r: Root| -> Src {
            let mut r = r;
            for _ in 0..64 {
                if tainted.contains(&r) {
                    return Src::Unknown;
                }
                let d = defs.get(&r).map(Vec::as_slice).unwrap_or(&[]);
                match r {
                    Root::Upvar(k) => {
                        return if d.is_empty() {
                            Src::Param(k)
                        } else {
                            Src::Unknown
                        };
                    }
                    Root::Local(l) if (1..=arg_count).contains(&l.as_usize()) => {
                        return if nested || !d.is_empty() {
                            Src::Unknown
                        } else {
                            Src::Param(l.as_usize() - 1)
                        };
                    }
                    _ => {}
                }
                match d {
                    [Def::Alias(x)] => r = *x,
                    [Def::Const(c)] => return Src::Const(c.clone()),
                    _ => return Src::Unknown,
                }
            }
            Src::Unknown
        };
        let mut roots: Vec<Root> = (0..body.local_decls.len())
            .map(|l| Root::Local(mir::Local::from_usize(l)))
            .collect();
        roots.extend(defs.keys().copied());
        roots.extend(tainted.iter().copied());
        let srcs = roots.into_iter().map(|r| (r, resolve(r))).collect();
        // Every assignment of the root must lead to the same call.
        let origin_of = |r: Root| -> Option<DefId> {
            let mut r = r;
            for _ in 0..64 {
                match froms.get(&r).map(Vec::as_slice).unwrap_or(&[]) {
                    [From::Root(x)] => r = *x,
                    [From::Call(f)] => return Some(*f),
                    _ => return None,
                }
            }
            None
        };
        let origin = froms
            .keys()
            .filter_map(|r| origin_of(*r).map(|f| (*r, f)))
            .collect();
        Held {
            srcs,
            origin,
            ..held
        }
    }

    /// The root a place's value is read from: a local through `*`, a capture or a slot of the
    /// coroutine through `*`. `None` for anything else (a field of a local, an index).
    fn root(&self, p: &mir::Place<'_>) -> Option<Root> {
        use mir::ProjectionElem::{Deref, Downcast, Field};
        let proj = &p.projection[..];
        let derefs = |rest: &[mir::PlaceElem<'_>]| rest.iter().all(|e| matches!(e, Deref));
        let after_self = if self.coroutine && self.selves.contains(&p.local) {
            Some(match proj.first() {
                Some(Deref) => &proj[1..],
                _ => return None,
            })
        } else if self.nested && !self.coroutine && p.local.as_usize() == 1 {
            // A closure: `_1` is the closure, by value or behind a reference.
            Some(match proj.first() {
                Some(Deref) => &proj[1..],
                _ => proj,
            })
        } else {
            None
        };
        match after_self {
            None => derefs(proj).then_some(Root::Local(p.local)),
            Some(rest) => match rest {
                [Field(k, _), tail @ ..] if derefs(tail) => Some(Root::Upvar(k.as_usize())),
                [Downcast(_, v), Field(f, _), tail @ ..] if derefs(tail) => {
                    Some(Root::Slot(v.as_usize(), f.as_usize()))
                }
                _ => None,
            },
        }
    }

    /// A place as a root and the projections after it (`(*_1).2.0` in a closure: capture 2,
    /// then `.0`). `None` for a part of the closure or coroutine itself.
    fn split<'a, 'tcx>(
        &self,
        p: &'a mir::Place<'tcx>,
    ) -> Option<(Root, &'a [mir::PlaceElem<'tcx>])> {
        use mir::ProjectionElem::{Deref, Downcast, Field};
        let proj = &p.projection[..];
        let after_self = if self.coroutine && self.selves.contains(&p.local) {
            match proj.first() {
                Some(Deref) => Some(&proj[1..]),
                _ => return None,
            }
        } else if self.nested && !self.coroutine && p.local.as_usize() == 1 {
            Some(match proj.first() {
                Some(Deref) => &proj[1..],
                _ => proj,
            })
        } else {
            None
        };
        match after_self {
            None => Some((Root::Local(p.local), proj)),
            Some(rest) => match rest {
                [Field(k, _), tail @ ..] => Some((Root::Upvar(k.as_usize()), tail)),
                [Downcast(_, v), Field(f, _), tail @ ..] => {
                    Some((Root::Slot(v.as_usize(), f.as_usize()), tail))
                }
                _ => None,
            },
        }
    }

    /// The root an assignment to `p` defines (a whole local or slot) or changes (a capture).
    fn target_root(&self, p: &mir::Place<'_>) -> Option<Root> {
        match self.root(p)? {
            // `*_5 = ..` changes what `_5` points to; `*(slot) = ..` likewise.
            Root::Local(_) if !p.projection.is_empty() => None,
            Root::Slot(..)
                if p.projection
                    .iter()
                    .filter(|e| matches!(e, mir::ProjectionElem::Deref))
                    .count()
                    > 1 =>
            {
                None
            }
            r => Some(r),
        }
    }

    /// The root whose value a write to `p` may change: its capture or slot, or its local.
    fn base(&self, p: &mir::Place<'_>) -> Root {
        use mir::ProjectionElem::{Deref, Downcast, Field};
        let proj = &p.projection[..];
        if (self.coroutine && self.selves.contains(&p.local))
            || (self.nested && !self.coroutine && p.local.as_usize() == 1)
        {
            let rest = match proj.first() {
                Some(Deref) => &proj[1..],
                _ => proj,
            };
            match rest {
                [Field(k, _), ..] => return Root::Upvar(k.as_usize()),
                [Downcast(_, v), Field(f, _), ..] => return Root::Slot(v.as_usize(), f.as_usize()),
                _ => {}
            }
        }
        Root::Local(p.local)
    }

    /// The local function whose call produced an operand's value, if one did.
    fn origin_of(&self, op: &Operand<'_>) -> Option<DefId> {
        match op {
            Operand::Copy(p) | Operand::Move(p) => self.origin.get(&self.root(p)?).copied(),
            _ => None,
        }
    }

    /// What an operand of this body holds.
    fn of<'tcx>(
        &self,
        op: &Operand<'tcx>,
        constant: impl Fn(&Operand<'tcx>) -> Option<String>,
    ) -> Src {
        match op {
            Operand::Copy(p) | Operand::Move(p) => self
                .root(p)
                .and_then(|r| self.srcs.get(&r).cloned())
                .unwrap_or(Src::Unknown),
            c => constant(c).map_or(Src::Unknown, Src::Const),
        }
    }
}

/// Methods of cells, locks and atomics that only read the state behind their receiver.
const STATE_READS: &[&str] = &[
    "get",
    "load",
    "borrow",
    "try_borrow",
    "try_borrow_unguarded",
    "read",
    "try_read",
    "is_poisoned",
    "as_ptr",
];

fn last_segment(path: &str) -> String {
    let path = path.split('<').next().unwrap_or(path);
    path.rsplit("::").next().unwrap_or(path).to_string()
}

/// Types whose every instance holds state that a shared reference can change.
fn is_interior_name(n: &str) -> bool {
    matches!(
        n,
        "Cell"
            | "RefCell"
            | "OnceCell"
            | "UnsafeCell"
            | "Mutex"
            | "RwLock"
            | "OnceLock"
            | "LazyLock"
            | "LazyCell"
            | "Condvar"
            | "Once"
            | "Barrier"
    ) || n.starts_with("Atomic")
}

/// Nothing reachable from a value of `ty`, through references and the standard containers, can
/// change behind a shared reference. Unknown types (parameters, `dyn`, closures) may.
fn deep_freeze<'tcx>(tcx: TyCtxt<'tcx>, env: TypingEnv<'tcx>, ty: Ty<'tcx>, depth: usize) -> bool {
    if depth > 6 {
        return false;
    }
    match ty.kind() {
        ty::Bool | ty::Char | ty::Int(_) | ty::Uint(_) | ty::Float(_) | ty::Str | ty::Never => true,
        ty::Ref(_, t, _) | ty::RawPtr(t, _) | ty::Slice(t) | ty::Array(t, _) => {
            deep_freeze(tcx, env, *t, depth + 1)
        }
        ty::Tuple(ts) => ts.iter().all(|t| deep_freeze(tcx, env, t, depth + 1)),
        ty::Adt(def, args) => {
            if !ty.is_freeze(tcx, env) {
                return false;
            }
            let name = last_segment(&tcx.def_path_str(def.did()));
            if matches!(
                name.as_str(),
                "Vec"
                    | "String"
                    | "Box"
                    | "Option"
                    | "Result"
                    | "HashMap"
                    | "HashSet"
                    | "BTreeMap"
                    | "BTreeSet"
                    | "VecDeque"
                    | "PathBuf"
                    | "OsString"
                    | "Arc"
                    | "Global"
            ) {
                return args.types().all(|t| deep_freeze(tcx, env, t, depth + 1));
            }
            def.all_fields()
                .all(|f| deep_freeze(tcx, env, f.ty(tcx, *args).skip_normalization(), depth + 1))
        }
        _ => false,
    }
}

/// Every constant a body uses.
fn constants<'a, 'tcx>(body: &'a mir::Body<'tcx>) -> Vec<&'a mir::ConstOperand<'tcx>> {
    let mut out = Vec::new();
    for data in body.basic_blocks.iter() {
        for stmt in &data.statements {
            if let StatementKind::Assign(a) = &stmt.kind {
                match &a.1 {
                    Rvalue::Use(Operand::Constant(c), _)
                    | Rvalue::Cast(_, Operand::Constant(c), _) => out.push(&**c),
                    Rvalue::Aggregate(_, ops) => out.extend(ops.iter().filter_map(|o| match o {
                        Operand::Constant(c) => Some(&**c),
                        _ => None,
                    })),
                    _ => {}
                }
            }
        }
        if let TerminatorKind::Call { args, .. } = &data.terminator().kind {
            out.extend(args.iter().filter_map(|a| match &a.node {
                Operand::Constant(c) => Some(&**c),
                _ => None,
            }));
        }
    }
    out
}

/// Statics and `thread_local!` keys, and which of them are `#[psync::observed]`.
#[derive(Clone)]
pub struct Statics<'tcx> {
    tcx: TyCtxt<'tcx>,
    /// `(parent, name)` of the items marked observed: the attribute leaves a sibling
    /// `const __PSYNC_OBSERVED_<NAME>: () = ();`.
    observed: Rc<HashSet<(DefId, String)>>,
}

impl<'tcx> Statics<'tcx> {
    fn new(tcx: TyCtxt<'tcx>) -> Self {
        let observed = tcx
            .hir_body_owners()
            .filter(|o| tcx.def_kind(*o) == DefKind::Const)
            .filter_map(|o| {
                let name = tcx.opt_item_name(o.to_def_id())?;
                let marked = name.as_str().strip_prefix("__PSYNC_OBSERVED_")?.to_string();
                Some((tcx.parent(o.to_def_id()), marked))
            })
            .collect();
        Self {
            tcx,
            observed: Rc::new(observed),
        }
    }

    /// `graph::PEAK`: the crate's name and the item's path.
    fn path(&self, def: DefId) -> String {
        let tcx = self.tcx;
        let path = display_path(tcx, def);
        if def.is_local() {
            format!("{}::{path}", tcx.crate_name(LOCAL_CRATE))
        } else {
            path
        }
    }

    fn observed(&self, def: DefId) -> bool {
        def.is_local()
            && self.tcx.opt_item_name(def).is_some_and(|n| {
                self.observed
                    .contains(&(self.tcx.parent(def), n.as_str().to_string()))
            })
    }

    /// The `static` a constant points to, or the `thread_local!` key it is (directly or as a
    /// promoted `&KEY`). Statics of published crates are left out: their internal state (runtime
    /// contexts, caches) is assumed not to change what the program computes.
    fn static_of(&self, c: &mir::ConstOperand<'tcx>, depth: usize) -> Option<DefId> {
        let tcx = self.tcx;
        let def = match c.const_ {
            mir::Const::Val(mir::ConstValue::Scalar(mir::interpret::Scalar::Ptr(ptr, _)), _) => {
                match tcx.try_get_global_alloc(ptr.provenance.alloc_id()) {
                    Some(mir::interpret::GlobalAlloc::Static(def)) => def,
                    _ => return None,
                }
            }
            mir::Const::Unevaluated(uv, ty) => {
                if let Some(p) = uv.promoted {
                    if depth > 2 {
                        return None;
                    }
                    let body = &tcx.promoted_mir(uv.def)[p];
                    return constants(body)
                        .into_iter()
                        .find_map(|c| self.static_of(c, depth + 1));
                }
                let mut t = ty;
                while let ty::Ref(_, inner, _) = t.kind() {
                    t = *inner;
                }
                let key = matches!(t.kind(), ty::Adt(d, _) if last_segment(&tcx.def_path_str(d.did())) == "LocalKey");
                if !(key && tcx.def_kind(uv.def) == DefKind::Const) {
                    return None;
                }
                uv.def
            }
            _ => return None,
        };
        (!is_registry(tcx, def) && !OPAQUE_STD.contains(&tcx.crate_name(def.krate).as_str()))
            .then_some(def)
    }
}

/// What a root of one body was assigned, for [`Origins`].
#[derive(Clone)]
enum Def<'tcx> {
    /// A copy or move of a place's value (a pointer stored there).
    Load(mir::Place<'tcx>),
    /// A borrow of a place, or a raw pointer to it.
    Ref(mir::Place<'tcx>),
    /// A constant: a static, a thread-local key, or something else.
    Const(mir::ConstOperand<'tcx>),
    /// The result of a standard-library call: a new value (`new`, `default`, ..), or a pointer
    /// derived from its first argument (`lock`, `unwrap`, `deref`, `borrow_mut`).
    Std(Option<Operand<'tcx>>, bool),
    Other,
}

/// Where the objects that a body's pointers point to live: the body's parameters (or captures),
/// statics, or values it owns. A pointer loaded from inside an object is named by that object:
/// what a `&'static Timers` stored in `TIMERS` points to is named `TIMERS`.
struct Origins<'tcx> {
    defs: HashMap<Root, Vec<Def<'tcx>>>,
    arg_count: usize,
    nested: bool,
    /// Each root's answer, once known (`None`: being computed, so a cycle: unknown).
    memo: std::cell::RefCell<HashMap<Root, Option<Ident>>>,
}

impl<'tcx> Origins<'tcx> {
    fn new(tcx: TyCtxt<'tcx>, held: &Held, body: &mir::Body<'tcx>) -> Self {
        let mut defs: HashMap<Root, Vec<Def<'tcx>>> = HashMap::new();
        let mut put = |place: &mir::Place<'tcx>, def: Def<'tcx>| match held.target_root(place) {
            Some(r) => defs.entry(r).or_default().push(def),
            None => defs.entry(held.base(place)).or_default().push(Def::Other),
        };
        for data in body.basic_blocks.iter() {
            for stmt in &data.statements {
                if let StatementKind::Assign(a) = &stmt.kind {
                    let (place, rv) = &**a;
                    let def = match rv {
                        Rvalue::Use(Operand::Copy(p) | Operand::Move(p), _)
                        | Rvalue::CopyForDeref(p)
                        | Rvalue::Cast(_, Operand::Copy(p) | Operand::Move(p), _) => Def::Load(*p),
                        Rvalue::Use(Operand::Constant(c), _)
                        | Rvalue::Cast(_, Operand::Constant(c), _) => Def::Const(**c),
                        Rvalue::Ref(_, _, p) | Rvalue::RawPtr(_, p) => Def::Ref(*p),
                        _ => Def::Other,
                    };
                    put(place, def);
                }
            }
            if let TerminatorKind::Call {
                func,
                args,
                destination,
                ..
            } = &data.terminator().kind
            {
                let def = match func.const_fn_def() {
                    Some((callee, _))
                        if OPAQUE_STD.contains(&tcx.crate_name(callee.krate).as_str()) =>
                    {
                        let name = tcx
                            .opt_item_name(callee)
                            .map(|n| n.to_string())
                            .unwrap_or_default();
                        let fresh = matches!(
                            name.as_str(),
                            "new"
                                | "default"
                                | "from"
                                | "with_capacity"
                                | "new_in"
                                | "pin"
                                | "new_cyclic"
                        );
                        Def::Std(args.first().map(|a| a.node.clone()), fresh)
                    }
                    _ => Def::Other,
                };
                put(destination, def);
            }
        }
        Self {
            defs,
            arg_count: body.arg_count,
            nested: held.nested,
            memo: Default::default(),
        }
    }

    /// The object an operand's pointer value points into.
    fn operand(&self, st: &Statics<'tcx>, held: &Held, op: &Operand<'tcx>, depth: usize) -> Ident {
        match op {
            Operand::Copy(p) | Operand::Move(p) => self.load(st, held, p, depth),
            Operand::Constant(c) => self.constant(st, c),
            _ => Ident::Unknown,
        }
    }

    fn constant(&self, st: &Statics<'tcx>, c: &mir::ConstOperand<'tcx>) -> Ident {
        match st.static_of(c, 0) {
            Some(def) => Ident::Static(st.path(def), st.observed(def)),
            None => Ident::Unknown,
        }
    }

    /// The pointer stored at `p`: a whole root holds what it was assigned; a pointer read from
    /// behind another pointer is named by the object it was read from.
    fn load(&self, st: &Statics<'tcx>, held: &Held, p: &mir::Place<'tcx>, depth: usize) -> Ident {
        let Some((root, rest)) = held.split(p) else {
            return Ident::Unknown;
        };
        if rest.iter().any(|e| matches!(e, mir::ProjectionElem::Deref)) {
            self.object(st, held, p, depth)
        } else {
            self.value(st, held, root, depth)
        }
    }

    /// The object a place lies in: behind a pointer, what the pointer points into; otherwise a
    /// value this body owns.
    fn object(&self, st: &Statics<'tcx>, held: &Held, p: &mir::Place<'tcx>, depth: usize) -> Ident {
        let Some((root, rest)) = held.split(p) else {
            return Ident::Unknown;
        };
        if rest.iter().any(|e| matches!(e, mir::ProjectionElem::Deref)) {
            self.value(st, held, root, depth)
        } else {
            Ident::Fresh
        }
    }

    /// What the pointer held by a root points into.
    fn value(&self, st: &Statics<'tcx>, held: &Held, root: Root, depth: usize) -> Ident {
        if depth > 32 {
            return Ident::Unknown;
        }
        match self.memo.borrow().get(&root) {
            Some(Some(known)) => return known.clone(),
            Some(None) => return Ident::Unknown,
            None => {}
        }
        self.memo.borrow_mut().insert(root, None);
        let answer = self.compute(st, held, root, depth);
        self.memo.borrow_mut().insert(root, Some(answer.clone()));
        answer
    }

    fn compute(&self, st: &Statics<'tcx>, held: &Held, root: Root, depth: usize) -> Ident {
        let Some(defs) = self.defs.get(&root) else {
            return match root {
                Root::Upvar(k) => Ident::Param(k),
                Root::Local(l) if !self.nested && (1..=self.arg_count).contains(&l.as_usize()) => {
                    Ident::Param(l.as_usize() - 1)
                }
                _ => Ident::Unknown,
            };
        };
        let mut out: Option<Ident> = None;
        for def in defs {
            let i = match def {
                Def::Load(p) => self.load(st, held, p, depth + 1),
                Def::Ref(p) => self.object(st, held, p, depth + 1),
                Def::Const(c) => self.constant(st, c),
                Def::Std(_, true) => Ident::Fresh,
                Def::Std(Some(op), false) => {
                    // `deref_mut(&mut guard)`: through the borrow, to what the guard holds.
                    let through = match op {
                        Operand::Copy(p) | Operand::Move(p) => match held.split(p) {
                            Some((r, [])) => match self.defs.get(&r).map(Vec::as_slice) {
                                Some([Def::Ref(q)]) => match held.split(q) {
                                    Some((qr, qrest))
                                        if !qrest
                                            .iter()
                                            .any(|e| matches!(e, mir::ProjectionElem::Deref)) =>
                                    {
                                        Some(self.value(st, held, qr, depth + 1))
                                    }
                                    _ => None,
                                },
                                _ => None,
                            },
                            _ => None,
                        },
                        _ => None,
                    };
                    through.unwrap_or_else(|| self.operand(st, held, op, depth + 1))
                }
                Def::Std(None, false) | Def::Other => Ident::Unknown,
            };
            match &out {
                None => out = Some(i),
                Some(o) if *o == i => {}
                Some(_) => return Ident::Unknown,
            }
        }
        out.unwrap_or(Ident::Unknown)
    }
}

/// A call from one body to a local body: a function, or a closure or coroutine it creates.
#[derive(Clone, Debug)]
pub struct Edge {
    callee: DefId,
    /// What the call passes as each of the callee's parameters.
    srcs: Vec<Src>,
    /// Where the objects behind those parameters live.
    idents: Vec<Ident>,
    span: Span,
    /// The callee's path, recorded in the effects' call chains (`None` for nested bodies).
    via: Option<Arc<str>>,
}

/// One body's own effects (everything but its calls of local bodies), and those calls.
#[derive(Debug)]
pub struct Local {
    own: Summary,
    calls: Vec<Edge>,
}

/// The state of Tarjan's algorithm.
#[derive(Default)]
struct Tarjan {
    next: usize,
    index: HashMap<DefId, usize>,
    low: HashMap<DefId, usize>,
    stack: Vec<DefId>,
    on_stack: HashSet<DefId>,
}

/// A definition's path for people: `load` rather than `load::{closure#0}`.
fn display_path(tcx: TyCtxt<'_>, def_id: DefId) -> String {
    let path = tcx.def_path_str(def_id);
    let mut out = String::with_capacity(path.len());
    let mut rest = path.as_str();
    while let Some(at) = rest.find("::{") {
        out.push_str(&rest[..at]);
        rest = match rest[at..].find('}') {
            Some(end) => &rest[at + end + 1..],
            None => "",
        };
    }
    out.push_str(rest);
    out
}

/// The span of the first call in `def_id`'s body (or the closures and coroutines it creates)
/// written by the user rather than generated by the macro, to point at a chain's own statements.
fn user_span(tcx: TyCtxt<'_>, def_id: DefId) -> Option<Span> {
    if !def_id.is_local() || !tcx.is_mir_available(def_id) {
        return None;
    }
    let body = tcx.optimized_mir(def_id);
    // psync's own markers (`stmt_at`, `prefix_at`, ..) are generated, whatever their span says.
    let marker = |func: &Operand<'_>| {
        func.const_fn_def()
            .is_some_and(|(callee, _)| tcx.crate_name(callee.krate).as_str() == "psync")
    };
    let own = body.basic_blocks.iter().find_map(|data| {
        let t = data.terminator();
        let span = t.source_info.span;
        let TerminatorKind::Call { func, .. } = &t.kind else {
            return None;
        };
        (!span.from_expansion() && !marker(func)).then_some(span)
    });
    own.or_else(|| {
        body.basic_blocks
            .iter()
            .flat_map(|d| &d.statements)
            .find_map(|stmt| {
                if let StatementKind::Assign(assign) = &stmt.kind
                    && let Rvalue::Aggregate(kind, _) = &assign.1
                    && let AggregateKind::Closure(nested, _)
                    | AggregateKind::Coroutine(nested, _)
                    | AggregateKind::CoroutineClosure(nested, _) = **kind
                {
                    user_span(tcx, nested)
                } else {
                    None
                }
            })
    })
}

/// Crates whose functions are never followed: their I/O is recognized by path instead.
const OPAQUE_STD: &[&str] = &["std", "core", "alloc", "proc_macro", "test"];

/// Functions whose only call through a function pointer is known to have no effect beyond the
/// value's own memory. `Bytes::is_unique` calls its vtable's `is_unique`. `Vtable` is private to
/// `bytes`, so every vtable is its own: static, owned, promotable (even and odd), shared, and
/// `BytesMut`'s shared one. Each `is_unique` of these returns `false` or loads a reference count
/// (read in `bytes` 1.12.2).
const PURE_FN_POINTERS: &[&str] = &["bytes::Bytes::is_unique"];

/// A send on a channel to another task, or a spawn: an ordered write of the channel (or task)
/// domain. The task that receives runs out of sight, so its effects are not known here.
fn transport_effect(krate: &str, path: &str, name: &str) -> Option<(Domain, Access)> {
    let channel = |kind: &str| Some((Domain::Service(format!("channel {kind}")), Access::Ordered));
    match krate {
        "tokio" => {
            if path.contains("sync::mpsc")
                && (matches!(name, "send" | "try_send" | "send_timeout" | "blocking_send")
                    || path.contains("Permit"))
            {
                return channel("tokio::sync::mpsc");
            }
            if path.contains("sync::oneshot::Sender") && name == "send" {
                return channel("tokio::sync::oneshot");
            }
            if path.contains("sync::watch::Sender") && name.starts_with("send") {
                return channel("tokio::sync::watch");
            }
            if path.contains("sync::broadcast::Sender") && name == "send" {
                return channel("tokio::sync::broadcast");
            }
            if name.starts_with("spawn") && (path.contains("task") || path.contains("runtime")) {
                return Some((Domain::Service("task".into()), Access::Ordered));
            }
            None
        }
        "futures_channel" => {
            let sends = matches!(
                name,
                "send" | "try_send" | "start_send" | "unbounded_send" | "do_send_b" | "do_send_nb"
            );
            (sends && (path.contains("mpsc") || path.contains("oneshot")))
                .then(|| channel("futures_channel"))
                .flatten()
        }
        "std" => {
            if (path.contains("sync::mpsc") || path.contains("sync::mpmc"))
                && matches!(name, "send" | "try_send" | "send_timeout")
            {
                return channel("std::sync::mpsc");
            }
            if path.contains("thread") && name == "spawn" {
                return Some((Domain::Service("task".into()), Access::Ordered));
            }
            None
        }
        _ => None,
    }
}

/// An HTTP request built with the `http` crate (RFC 9110). Only the literal safe-method
/// constructors (`Request::get`, `head`, `options`, `trace`) read; every other constructor
/// (`post`, `put`, `delete`, `patch`, `connect`, `new`, `builder`, `from_parts`) and every way of
/// setting the method (`Builder::method`, `method_mut`) is an ordered write: the method is not
/// known here, and a request that may change the server keeps its place.
fn http_effect(krate: &str, path: &str, name: &str) -> Option<Access> {
    if krate != "http" {
        return None;
    }
    if path.contains("Builder") {
        return (name == "method").then_some(Access::Ordered);
    }
    if !path.contains("Request") {
        return None;
    }
    match name {
        "get" | "head" | "options" | "trace" => Some(Access::Read),
        "post" | "put" | "delete" | "patch" | "connect" | "new" | "builder" | "from_parts"
        | "method_mut" => Some(Access::Ordered),
        _ => None,
    }
}

/// The `log` facade's `Log` trait, which the program implements and sets: `enabled` reads the
/// logger's settings, `log` and `flush` write the log in order.
fn log_effect(trait_crate: &str, name: Option<rustc_span::Symbol>) -> Option<(Domain, Access)> {
    if trait_crate != "log" {
        return None;
    }
    match name?.as_str() {
        "enabled" => Some((Domain::Service("log".into()), Access::Read)),
        "log" | "flush" => Some((Domain::Output, Access::Ordered)),
        _ => None,
    }
}
/// Async runtimes and file helpers whose I/O is recognized by path, like std's.
const IO_CRATES: &[&str] = &[
    "tokio",
    "async_std",
    "smol",
    "async_fs",
    "async_process",
    "fs_err",
];

pub struct Analyzer<'tcx> {
    tcx: TyCtxt<'tcx>,
    memo: HashMap<DefId, Rc<Summary>>,
    /// Each body's own effects and its calls of local bodies, read from MIR once.
    locals: HashMap<DefId, Rc<Local>>,
    external: Option<HashMap<String, Rc<FnSummary>>>,
    /// Stable ids of crates the driver summarized.
    summarized: HashSet<String>,
    summary_dir: Option<PathBuf>,
    /// The crate being compiled comes from crates.io or git (not the user's workspace): its
    /// summaries keep only real I/O, never verbs of the APIs it calls internally.
    library: bool,
    /// Deferred trait methods resolved over the whole build by a previous run's link step.
    linked: BTreeMap<String, Resolved>,
    /// Statics and thread-locals, for hidden state.
    statics: Statics<'tcx>,
}

impl<'tcx> Analyzer<'tcx> {
    pub fn new(tcx: TyCtxt<'tcx>) -> Self {
        Self {
            tcx,
            memo: HashMap::new(),
            locals: HashMap::new(),
            external: None,
            summarized: HashSet::new(),
            summary_dir: std::env::var_os(env::SUMMARIES).map(PathBuf::from),
            library: is_registry(tcx, rustc_hir::def_id::CRATE_DEF_ID.to_def_id()),
            linked: std::env::var_os(env::LINKED)
                .and_then(|p| std::fs::read_to_string(p).ok())
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or_default(),
            statics: Statics::new(tcx),
        }
    }

    fn static_of(&self, c: &mir::ConstOperand<'tcx>, depth: usize) -> Option<DefId> {
        self.statics.static_of(c, depth)
    }
    fn static_path(&self, def: DefId) -> String {
        self.statics.path(def)
    }
    fn is_observed(&self, def: DefId) -> bool {
        self.statics.observed(def)
    }

    /// The hidden-state effects of a call into the standard library (`name`, resolved), from the
    /// types of its arguments and where the objects behind them live: a `Cell`, `RefCell`,
    /// `Mutex`, `RwLock`, atomic, `OnceCell`, lazy value or `thread_local!` key reached through a
    /// shared reference is read by the methods that only read (`get`, `load`, `borrow`, `read`,
    /// forcing a lazy value whose contents are immutable) and written by every other one.
    fn std_state(
        &self,
        name: &str,
        tys: &[Ty<'tcx>],
        idents: &[Ident],
        typing_env: TypingEnv<'tcx>,
        path: &str,
    ) -> Vec<Effect> {
        let tcx = self.tcx;
        let mut out = Vec::new();
        for (ty, ident) in tys.iter().zip(idents) {
            let pointee = match ty.kind() {
                ty::Ref(_, p, rustc_hir::Mutability::Not) | ty::RawPtr(p, _) => *p,
                _ => continue,
            };
            let adt = match pointee.kind() {
                ty::Adt(def, args) => Some((last_segment(&tcx.def_path_str(def.did())), *args)),
                _ => None,
            };
            let access = match &adt {
                Some((n, _)) if n == "LocalKey" => {
                    if matches!(name, "get" | "with_borrow") {
                        Access::Read
                    } else {
                        Access::Write
                    }
                }
                _ => {
                    let interior = if pointee.has_param() {
                        adt.as_ref().is_some_and(|(n, _)| is_interior_name(n))
                    } else {
                        !pointee.is_freeze(tcx, typing_env)
                    };
                    if !interior {
                        continue;
                    }
                    match &adt {
                        // Forcing a lazy value: a read when what it holds cannot change.
                        Some((n, args))
                            if matches!(n.as_str(), "LazyLock" | "LazyCell" | "Lazy")
                                && matches!(name, "deref" | "force" | "get") =>
                        {
                            if args.types().next().is_some_and(|t| {
                                !t.has_param() && deep_freeze(tcx, typing_env, t, 0)
                            }) {
                                Access::Read
                            } else {
                                Access::Write
                            }
                        }
                        _ if STATE_READS.contains(&name) => Access::Read,
                        _ => Access::Write,
                    }
                }
            };
            let (domain, arg) = match ident {
                Ident::Static(p, true) => (Domain::Observed(p.clone()), None),
                Ident::Static(p, false) => (Domain::State(p.clone()), None),
                Ident::Param(k) => (Domain::State(String::new()), Some(*k)),
                Ident::Fresh => continue,
                Ident::Unknown => (Domain::State(String::new()), None),
            };
            out.push(Effect {
                domain,
                access,
                target: None,
                arg,
                via: Via::one(path),
                passed: false,
            });
        }
        out
    }

    fn has_body(&self, def_id: DefId) -> bool {
        def_id.is_local()
            && matches!(
                self.tcx.def_kind(def_id),
                DefKind::Fn | DefKind::AssocFn | DefKind::Closure
            )
            && self.tcx.is_mir_available(def_id)
    }

    /// The effects of a local function, closure or coroutine, including the closures and
    /// coroutines it creates (an `async fn`'s body is a coroutine it returns), through every
    /// local callee.
    ///
    /// A summary is the least fixed point of `S(f) = own(f) ∪ ⋃ S(g)` over the local calls
    /// `f → g`. Recursive functions make the call graph cyclic, so the bodies are grouped into
    /// strongly connected components (Tarjan's algorithm, callees before callers), and each
    /// component is iterated until its summaries stop growing. Every member of a cycle then gets
    /// the effects of the whole cycle, whichever member is asked for first.
    pub fn summarize(&mut self, def_id: DefId) -> Rc<Summary> {
        if let Some(s) = self.memo.get(&def_id) {
            return s.clone();
        }
        if !self.has_body(def_id) {
            return Rc::new(Summary::default());
        }
        let mut walk = Tarjan::default();
        self.component(def_id, &mut walk);
        self.memo[&def_id].clone()
    }

    /// Tarjan's strongly connected components over local calls, from `v`. When `v` closes a
    /// component, its members' summaries are computed together and memoized.
    fn component(&mut self, v: DefId, t: &mut Tarjan) {
        let index = t.next;
        t.next += 1;
        t.index.insert(v, index);
        t.low.insert(v, index);
        t.stack.push(v);
        t.on_stack.insert(v);
        let local = self.local(v);
        for edge in &local.calls {
            let w = edge.callee;
            if self.memo.contains_key(&w) || !self.has_body(w) {
                continue;
            }
            if !t.index.contains_key(&w) {
                self.component(w, t);
                let low = t.low[&v].min(t.low[&w]);
                t.low.insert(v, low);
            } else if t.on_stack.contains(&w) {
                let low = t.low[&v].min(t.index[&w]);
                t.low.insert(v, low);
            }
        }
        if t.low[&v] != index {
            return;
        }
        // `v` is the root of a component: its members are on the stack above it.
        let mut members = Vec::new();
        while let Some(w) = t.stack.pop() {
            t.on_stack.remove(&w);
            members.push(w);
            if w == v {
                break;
            }
        }
        let locals: Vec<Rc<Local>> = members.iter().map(|m| self.local(*m)).collect();
        let mut current: HashMap<DefId, Summary> = members
            .iter()
            .zip(&locals)
            .map(|(m, l)| (*m, l.own.clone()))
            .collect();
        // Summaries only grow, and there are finitely many distinct effects: this terminates.
        // A component without a cycle (one member, not calling itself) takes one round.
        loop {
            let mut changed = false;
            for (m, local) in members.iter().zip(&locals) {
                for edge in &local.calls {
                    // A finished callee is shared, not copied; a member of this component is
                    // copied, since `summary` below may be the same entry.
                    let callee: Rc<Summary> = match self.memo.get(&edge.callee) {
                        Some(done) => done.clone(),
                        None => Rc::new(current.get(&edge.callee).cloned().unwrap_or_default()),
                    };
                    let summary = current.get_mut(m).expect("member");
                    let before = summary.size();
                    summary.absorb(
                        &callee,
                        edge.span,
                        edge.via.as_ref(),
                        Some(&edge.srcs),
                        Some(&edge.idents),
                    );
                    summary.opaque.sort();
                    summary.opaque.dedup();
                    changed |= summary.size() != before;
                }
            }
            if !changed {
                break;
            }
        }
        for (m, summary) in current {
            self.memo.insert(m, Rc::new(summary));
        }
    }

    /// What one body does by itself, and which local bodies it calls, read from its MIR.
    fn local(&mut self, def_id: DefId) -> Rc<Local> {
        if let Some(l) = self.locals.get(&def_id) {
            return l.clone();
        }
        let tcx = self.tcx;
        let body = tcx.optimized_mir(def_id);
        let typing_env = TypingEnv::post_analysis(tcx, def_id);
        let mut own = Summary::default();
        let mut calls = Vec::new();
        let held = Held::new(tcx, def_id, body, |op| self.string_constant(op));
        let origins = Origins::new(tcx, &held, body);
        let statics = self.statics.clone();
        // Libraries keep no hidden state (see `Statics::static_of`): nothing to follow.
        let library = self.library;
        let ident = |op: &Operand<'tcx>| {
            if library {
                Ident::Unknown
            } else {
                origins.operand(&statics, &held, op, 0)
            }
        };
        // A `static mut` named anywhere in the body: written (it can be changed without a call).
        if !self.library {
            for c in constants(body) {
                if let Some(def) = self.static_of(c, 0)
                    && tcx.static_mutability(def) == Some(rustc_hir::Mutability::Mut)
                {
                    let (path, observed) = (self.static_path(def), self.is_observed(def));
                    own.add(
                        Effect {
                            domain: if observed {
                                Domain::Observed(path.clone())
                            } else {
                                Domain::State(path.clone())
                            },
                            access: Access::Write,
                            target: None,
                            arg: None,
                            via: Via::one(path),
                            passed: false,
                        },
                        c.span,
                    );
                }
            }
        }
        for data in body.basic_blocks.iter() {
            for stmt in &data.statements {
                if let StatementKind::Assign(assign) = &stmt.kind
                    && let Rvalue::Aggregate(kind, operands) = &assign.1
                    && let AggregateKind::Closure(nested, _)
                    | AggregateKind::Coroutine(nested, _)
                    | AggregateKind::CoroutineClosure(nested, _) = **kind
                {
                    // A closure's or coroutine's captures, in order: what `Param(k)` means in its
                    // body. (An async closure's body is another coroutine: not followed.)
                    let (srcs, idents) = match **kind {
                        AggregateKind::CoroutineClosure(..) => (Vec::new(), Vec::new()),
                        _ => (
                            operands
                                .iter()
                                .map(|op| held.of(op, |c| self.string_constant(c)))
                                .collect(),
                            operands.iter().map(ident).collect(),
                        ),
                    };
                    calls.push(Edge {
                        callee: nested,
                        srcs,
                        idents,
                        span: stmt.source_info.span,
                        via: None,
                    });
                }
            }
            let terminator = data.terminator();
            if let TerminatorKind::Call { func, args, .. } = &terminator.kind {
                let span = terminator.source_info.span;
                match func.const_fn_def() {
                    Some((callee, gargs)) => {
                        let args: Vec<&Operand<'tcx>> = args.iter().map(|a| &a.node).collect();
                        let srcs: Vec<Src> = args
                            .iter()
                            .map(|a| held.of(a, |c| self.string_constant(c)))
                            .collect();
                        let origin = args.first().and_then(|a| held.origin_of(a));
                        let idents: Vec<Ident> = args.iter().map(|a| ident(a)).collect();
                        let tys: Vec<Ty<'tcx>> = args.iter().map(|a| a.ty(body, tcx)).collect();
                        self.call(
                            &mut own,
                            Some(&mut calls),
                            typing_env,
                            callee,
                            gargs,
                            &args,
                            &srcs,
                            origin,
                            span,
                            &tys,
                            &idents,
                        );
                    }
                    // Named by the function whose body makes it, so that a reader (and a
                    // shipped rule) can tell one function pointer from another.
                    None if PURE_FN_POINTERS.contains(&tcx.def_path_str(def_id).as_str()) => {}
                    // In a library, as its `dyn` calls: under the library-opacity premise that
                    // `cert` prints for every call from the user's code into it.
                    None if self.library => {}
                    None => own.opaque.push(format!(
                        "call through a function pointer in {}",
                        tcx.def_path_str(def_id)
                    )),
                }
            }
        }
        own.opaque.sort();
        own.opaque.dedup();
        let local = Rc::new(Local { own, calls });
        self.locals.insert(def_id, local.clone());
        local
    }

    /// Add the effects of calling `callee` to `summary`. With `calls`, a call of a local body is
    /// recorded there instead of followed (for [`Self::component`]).
    #[allow(clippy::too_many_arguments)]
    fn call(
        &mut self,
        summary: &mut Summary,
        calls: Option<&mut Vec<Edge>>,
        typing_env: TypingEnv<'tcx>,
        callee: DefId,
        gargs: GenericArgs<'tcx>,
        args: &[&Operand<'tcx>],
        srcs: &[Src],
        origin: Option<DefId>,
        span: Span,
        tys: &[Ty<'tcx>],
        idents: &[Ident],
    ) {
        let tcx = self.tcx;
        let instance = Instance::try_resolve(tcx, typing_env, callee, gargs)
            .ok()
            .flatten();
        let resolved = instance.map(|i| i.def_id()).unwrap_or(callee);
        // A trait method called through `dyn`, or on a generic the compiler cannot resolve here:
        // its implementations may be anywhere in the build, so the link step resolves it. A
        // library's trait too (`sqlx::SqlSafeStr`, called in the user's generic wrapper): its
        // implementations in libraries rest on their opacity, which the link step records.
        let unresolved = match instance {
            Some(i) => matches!(i.def, InstanceKind::Virtual(..)),
            None => true,
        };
        if unresolved
            && let Some(trait_id) = tcx.trait_of_assoc(callee)
            && !self.library
            && !OPAQUE_STD.contains(&tcx.crate_name(trait_id.krate).as_str())
            && log_effect(
                tcx.crate_name(trait_id.krate).as_str(),
                tcx.opt_item_name(callee),
            )
            .is_none()
        {
            let key = format!("{:?}", tcx.def_path_hash(callee));
            let path = display_path(tcx, callee);
            if let Some(r) = self.linked.get(&key) {
                let hop: Arc<str> = Arc::from(path.as_str());
                for e in &r.effects {
                    let Some(mut e) = at_call(e, None, None) else {
                        continue;
                    };
                    e.via.push_front(hop.clone());
                    summary.add(e, span);
                }
                summary.panics |= r.panics;
                // An implementation calls what could not be seen through: its effects are a
                // lower bound (see `Resolved::opaque`).
                if r.opaque {
                    summary
                        .opaque
                        .push(format!("dyn {path}: an implementation is not seen through"));
                }
            }
            if !summary.deferred.contains(&key) {
                summary.deferred.push(key);
            }
            return;
        }
        // The `log` facade's trait, through `dyn` (the rest were deferred above).
        if unresolved
            && !self.library
            && let Some(trait_id) = tcx.trait_of_assoc(callee)
            && !OPAQUE_STD.contains(&tcx.crate_name(trait_id.krate).as_str())
        {
            // The `log` facade's logger, set by the program: a shipped spec, not "unknown".
            // `enabled` asks it whether to log; `log` and `flush` write the log, in order.
            match log_effect(
                tcx.crate_name(trait_id.krate).as_str(),
                tcx.opt_item_name(callee),
            ) {
                Some((domain, access)) => summary.add(
                    Effect {
                        domain,
                        access,
                        target: None,
                        via: Via::one(display_path(tcx, callee)),
                        arg: None,
                        passed: false,
                    },
                    span,
                ),
                None => summary
                    .opaque
                    .push(format!("dyn {}", display_path(tcx, callee))),
            }
        }
        let path = display_path(tcx, resolved);
        let krate = tcx.crate_name(resolved.krate);
        let krate = krate.as_str();
        let name = tcx
            .opt_item_name(resolved)
            .map(|n| n.to_string())
            .unwrap_or_default();
        let target = args.first().and_then(|a| self.string_constant(a));
        // The target of an operation on the call's argument `j`: a constant, or the caller's
        // parameter it holds.
        let on = |j: usize| match srcs.get(j) {
            Some(Src::Const(c)) => (Some(c.clone()), None),
            Some(Src::Param(k)) => (None, Some(*k)),
            _ => (None, None),
        };
        // What the standard library does to the objects behind its arguments: a cell, lock,
        // atomic or thread-local reached through a shared reference.
        // (Not in the code `#[psync::graph]` generates around the statements: its own
        // bookkeeping, such as a synchronous chain's progress counter, is not the program's.)
        if krate != "psync"
            && !self.library
            && OPAQUE_STD.contains(&krate)
            && !psync_generated(tcx, span)
        {
            for e in self.std_state(&name, tys, idents, typing_env, &path) {
                summary.add(e, span);
            }
        }
        let mut add = |domain, access, (target, arg): (Option<String>, Option<usize>)| {
            summary.add(
                Effect {
                    domain,
                    access,
                    target,
                    via: Via::one(path.as_str()),
                    arg,
                    passed: false,
                },
                span,
            )
        };
        let library = self.library;
        // psync's own runtime helpers are the generated code's plumbing.
        if krate == "psync" {
            return;
        }
        // Explicit panics in the user's code are exits too: a write must not run before them.
        if !library && panicking(krate, &path, &name) {
            summary.panics = true;
            return;
        }
        // A message to another task, or a new task: an ordered write of the channel (or task)
        // domain, in libraries too (an HTTP client's requests reach its connection task this
        // way). What runs downstream runs after the call, so it must not move before what came
        // first: a database read followed by a send could otherwise see the receiver's write.
        // - A spawn of a closure or async block whose body is here (the user's code) adds that
        //   body's effects, and nothing more (a task's panic stays in the task).
        // - Any other spawn, and every send, runs code psync does not see, which may do
        //   anything: an ordered write of `downstream of <kind>`, a service of the external class
        //   (`psync_graph`'s `typed`), and a write of any file and of any state (`State("")`
        //   without `arg`). A receiver loop in the analysed code is not followed: no send in the
        //   corpus has one, and its receiver may hand the message on through shared memory.
        if let Some((domain, access)) = transport_effect(krate, &path, &name) {
            let kind = match &domain {
                Domain::Service(kind) => kind.clone(),
                _ => String::new(),
            };
            add(domain, access, (None, None));
            let spawned: Vec<DefId> = if kind == "task" && !library {
                tys.iter()
                    .filter_map(|t| {
                        tcx.try_normalize_erasing_regions(typing_env, ty::Unnormalized::new(*t))
                            .ok()
                            .and_then(coroutine_of)
                    })
                    .filter(|d| self.has_body(*d))
                    .collect()
            } else {
                Vec::new()
            };
            if spawned.is_empty() {
                let anything = [
                    (
                        Domain::Service(format!("{DOWNSTREAM}{kind}")),
                        Access::Ordered,
                    ),
                    (Domain::Fs, Access::Write),
                    (Domain::State(String::new()), Access::Write),
                ];
                for (domain, access) in anything {
                    summary.add(
                        Effect {
                            domain,
                            access,
                            target: None,
                            via: Via::one(path.as_str()),
                            arg: None,
                            passed: false,
                        },
                        span,
                    );
                }
            }
            let mut calls = calls;
            for body in spawned {
                match calls.as_deref_mut() {
                    // Its captures are not the call's arguments: no parameter is passed.
                    Some(calls) => calls.push(Edge {
                        callee: body,
                        srcs: Vec::new(),
                        idents: Vec::new(),
                        span,
                        via: None,
                    }),
                    None => {
                        let inner = self.summarize(body);
                        let hop: Arc<str> = Arc::from(path.as_str());
                        let panics = summary.panics;
                        summary.absorb(&inner, span, Some(&hop), Some(&[]), Some(&[]));
                        summary.panics = panics;
                    }
                }
            }
            return;
        }
        // An HTTP request made with the `http` crate: RFC 9110's safe methods, as literal
        // constructors, read; any other way of setting the method writes.
        if let Some(access) = http_effect(krate, &path, &name) {
            add(Domain::Service("HTTP".into()), access, (None, None));
            return;
        }
        if OPAQUE_STD.contains(&krate) || IO_CRATES.contains(&krate) {
            // Generic I/O helpers (`AsyncWriteExt::shutdown`, `Write::write_all`) act on whatever
            // writer they are given: the receiver's type is the resource.
            let self_ty = tcx
                .trait_of_assoc(callee)
                .and_then(|_| gargs.types().next())
                .map(|t| format!("{t}"));
            if !library
                && let Some((domain, access)) = io_trait_effect(&path, &name, self_ty.as_deref())
            {
                add(domain, access, (None, None));
                return;
            }
            if let Some((domain, access, keeps_target)) = io_effect(&path, &name)
                // Inside libraries, socket traffic is transport, not meaning: every request
                // writes to a socket.
                && !(library && domain == Domain::Net)
            {
                // `copy(from, to)`, `rename(from, to)`, `hard_link(original, link)`,
                // `symlink(original, link)`: the second path is written too. `copy` only reads
                // its source.
                let second = (domain == Domain::Fs && keeps_target)
                    .then(|| two_path_fs(&name))
                    .flatten();
                match second {
                    Some(first_access) => {
                        add(Domain::Fs, first_access, on(0));
                        add(Domain::Fs, Access::Write, on(1));
                    }
                    None => add(
                        domain,
                        access,
                        if keeps_target { on(0) } else { (None, None) },
                    ),
                }
            }
            return;
        }
        if resolved.is_local() {
            // Polling the future that a call of `async fn f` in this body returned: its effects
            // came with that call, with its arguments substituted. Followed again here, the
            // captures would be unknown.
            if tcx.is_coroutine(resolved) && origin.is_some_and(|f| tcx.parent(resolved) == f) {
                return;
            }
            match calls {
                Some(calls) if self.has_body(resolved) => calls.push(Edge {
                    callee: resolved,
                    srcs: srcs.to_vec(),
                    idents: idents.to_vec(),
                    span,
                    via: Some(Arc::from(path.as_str())),
                }),
                _ => {
                    let inner = self.summarize(resolved);
                    let hop: Arc<str> = Arc::from(path.as_str());
                    summary.absorb(&inner, span, Some(&hop), Some(srcs), Some(idents));
                }
            }
            if !self.has_body(resolved) && !library {
                self.by_name(summary, &path, &name, target, span);
            }
            return;
        }
        // Another crate. Its summary says what its body does; at the boundary between the user's
        // code and a published API, the API's verb says what the call means.
        let key = format!("{:?}", tcx.def_path_hash(resolved));
        let external = self.external().get(&key).cloned();
        let use_verb = !library
            && is_registry(tcx, resolved)
            && returns_future(tcx, resolved)
            && psync_graph::verb_of(&name).is_some()
            && !is_plumbing(&name);
        let summarized = self
            .summarized
            .contains(&format!("{:?}", tcx.stable_crate_id(resolved.krate)));
        // A library's summary leaves out its internal state, `dyn` calls and panics (see
        // `Statics::static_of`): whatever rests on this call rests on that, a premise `cert`
        // prints, named by the crate. A read of a service of its own, so it orders nothing.
        if !library && !use_verb && is_registry(tcx, resolved) && (summarized || external.is_some())
        {
            summary.add(
                Effect {
                    domain: Domain::Service(format!("{LIBRARY_SERVICE}{krate}")),
                    access: Access::Read,
                    target: None,
                    via: Via::one(path.as_str()),
                    arg: None,
                    passed: false,
                },
                span,
            );
        }
        match external {
            // Summarized, without effects.
            None if summarized && !use_verb => {}
            Some(s) if !use_verb => {
                let hop: Arc<str> = Arc::from(path.as_str());
                for effect in &s.effects {
                    let Some(mut effect) = at_call(effect, Some(srcs), Some(idents)) else {
                        continue;
                    };
                    effect.via.push_front(hop.clone());
                    summary.add(effect, span);
                }
                summary.opaque.extend(s.opaque.iter().cloned());
                summary.panics |= s.panics;
                for d in &s.deferred {
                    if !summary.deferred.contains(d) {
                        summary.deferred.push(d.clone());
                    }
                }
            }
            _ if library || !returns_future(tcx, resolved) => {}
            _ => self.by_name(summary, &path, &name, target, span),
        }
    }

    /// Classify a call into another crate's API by the verb its name starts with.
    fn by_name(
        &self,
        summary: &mut Summary,
        path: &str,
        name: &str,
        target: Option<String>,
        span: Span,
    ) {
        let verb = if is_plumbing(name) {
            None
        } else {
            psync_graph::verb_of(name)
        };
        let Some(verb) = verb else {
            // Functions without a verb in crates without a summary (proc macros, build-only
            // crates) are usually helpers; record them for `cargo psync summaries`.
            if !name.is_empty() && !is_plumbing(name) {
                summary.opaque.push(path.to_string());
            }
            return;
        };
        let access = match verb {
            psync_graph::Verb::Read => Access::Read,
            psync_graph::Verb::Write => Access::Write,
            psync_graph::Verb::Ordered => Access::Ordered,
        };
        // The domain is what the function belongs to: `kube::Api::<K>` for `kube::Api::<K>::list`.
        let domain = path.rsplit_once("::").map_or(path, |(owner, _)| owner);
        summary.add(
            Effect {
                domain: Domain::Service(domain.to_string()),
                access,
                target,
                via: Via::one(path),
                arg: None,
                passed: false,
            },
            span,
        );
    }

    fn external(&mut self) -> &HashMap<String, Rc<FnSummary>> {
        if self.external.is_none() {
            let mut map = HashMap::new();
            // Only the crates this one depends on: a call into another crate resolves to one of
            // them. The directory also holds every other crate of the build (and this crate's
            // own summary from the last pass), which this crate cannot call.
            if let Some(dir) = &self.summary_dir {
                for &cnum in self.tcx.crates(()) {
                    let file = dir.join(format!("{}.json", summary_name(self.tcx, cnum)));
                    let Some(krate) = std::fs::read_to_string(&file)
                        .ok()
                        .and_then(|t| CrateSummaries::from_json(&t).ok())
                    else {
                        continue;
                    };
                    self.summarized.insert(krate.crate_id.clone());
                    map.extend(krate.functions.into_iter().map(|(k, f)| (k, Rc::new(f))));
                }
            }
            self.external = Some(map);
        }
        self.external.as_ref().expect("loaded")
    }

    /// The value of a `&str` constant operand.
    fn string_constant(&self, op: &Operand<'tcx>) -> Option<String> {
        let Operand::Constant(c) = op else {
            return None;
        };
        let mir::Const::Val(value, ty) = c.const_ else {
            return None;
        };
        if !matches!(ty.kind(), ty::Ref(_, inner, _) if inner.is_str()) {
            return None;
        }
        let bytes = value.try_get_slice_bytes_for_diagnostics(self.tcx)?;
        String::from_utf8(bytes.to_vec()).ok()
    }

    /// The functions `#[psync::graph]` annotated: each contains the item `__PSYNC_GRAPH`.
    fn annotated(&self) -> Vec<DefId> {
        let tcx = self.tcx;
        tcx.hir_body_owners()
            .filter(|o| {
                tcx.def_kind(*o) == DefKind::Const
                    && tcx
                        .opt_item_name(o.to_def_id())
                        .is_some_and(|n| n.as_str() == "__PSYNC_GRAPH")
            })
            .map(|o| tcx.parent(o.to_def_id()))
            .collect()
    }

    /// Facts about every call in the annotated functions (and the closures and async blocks in
    /// them), keyed by the source location of the callee's name, for the macro's next expansion.
    /// What one call does, in terms of the call's own arguments: an effect's `arg` is the index
    /// of the argument that is its target.
    #[allow(clippy::too_many_arguments)]
    fn call_effects(
        &mut self,
        body: &mir::Body<'tcx>,
        typing_env: TypingEnv<'tcx>,
        callee: DefId,
        gargs: GenericArgs<'tcx>,
        args: &[&Operand<'tcx>],
        fn_span: Span,
    ) -> Summary {
        let tcx = self.tcx;
        let mut one = Summary::default();
        // In terms of the call's own arguments: the macro reads them at the call site.
        let srcs: Vec<Src> = (0..args.len()).map(Src::Param).collect();
        // A static named in the call is that static; any other argument is the macro's.
        let idents: Vec<Ident> = args
            .iter()
            .enumerate()
            .map(|(j, a)| match a {
                Operand::Constant(c) => self.static_of(c, 0).map_or(Ident::Param(j), |d| {
                    Ident::Static(self.static_path(d), self.is_observed(d))
                }),
                _ => Ident::Param(j),
            })
            .collect();
        let tys: Vec<Ty<'tcx>> = args.iter().map(|a| a.ty(body, tcx)).collect();
        self.call(
            &mut one, None, typing_env, callee, gargs, args, &srcs, None, fn_span, &tys, &idents,
        );
        one
    }

    /// Every call in a body, by block, with what it does in terms of its own arguments (as
    /// [`Self::call_effects`]). `cargo psync check` uses it to find which values a job's effects
    /// target (P5, gates).
    pub fn body_call_effects(&mut self, def_id: DefId) -> Vec<(mir::BasicBlock, Vec<Effect>)> {
        let tcx = self.tcx;
        let body = tcx.optimized_mir(def_id);
        let typing_env = TypingEnv::post_analysis(tcx, def_id);
        let mut out = Vec::new();
        for (bb, data) in body.basic_blocks.iter_enumerated() {
            let TerminatorKind::Call {
                func,
                args,
                fn_span,
                ..
            } = &data.terminator().kind
            else {
                continue;
            };
            let Some((callee, gargs)) = func.const_fn_def() else {
                continue;
            };
            if tcx.crate_name(callee.krate).as_str() == "psync" {
                continue;
            }
            let args: Vec<&Operand<'tcx>> = args.iter().map(|a| &a.node).collect();
            let one = self.call_effects(body, typing_env, callee, gargs, &args, *fn_span);
            out.push((bb, one.effects.into_iter().map(|l| l.effect).collect()));
        }
        out
    }

    fn call_facts(&mut self) -> BTreeMap<String, CallFact> {
        let tcx = self.tcx;
        let mut out = BTreeMap::new();
        // Each body with the annotated function it is in (itself, or the one its closure is in).
        let mut bodies: Vec<(DefId, DefId)> =
            self.annotated().into_iter().map(|d| (d, d)).collect();
        let mut seen = HashSet::new();
        let mut macros: BTreeMap<String, MacroFact> = BTreeMap::new();
        while let Some((def_id, root)) = bodies.pop() {
            if !seen.insert(def_id) || !self.has_body(def_id) {
                continue;
            }
            let body = tcx.optimized_mir(def_id);
            let typing_env = TypingEnv::post_analysis(tcx, def_id);
            // What a macro invocation's expansion does besides calls: `return`, `?`, `.await`, ..
            // (from the source), `static mut`s it names, writes through pointers, inline asm.
            if let Some(local) = def_id.as_local() {
                let mut exits = ExpansionExits {
                    tcx,
                    root,
                    within: None,
                    found: Vec::new(),
                };
                rustc_hir::intravisit::Visitor::visit_body(
                    &mut exits,
                    tcx.hir_body_owned_by(local),
                );
                for (at, why) in exits.found {
                    let m = entry(&mut macros, at);
                    if let Some(why) = why {
                        m.block(why);
                    }
                }
            }
            for c in constants(body) {
                if let Some(at) = invocation(tcx, root, c.span)
                    && let Some(def) = self.static_of(c, 0)
                    && tcx.static_mutability(def) == Some(rustc_hir::Mutability::Mut)
                {
                    let path = self.static_path(def);
                    entry(&mut macros, at).effects.push(Effect {
                        domain: if self.is_observed(def) {
                            Domain::Observed(path.clone())
                        } else {
                            Domain::State(path.clone())
                        },
                        access: Access::Write,
                        target: None,
                        arg: None,
                        via: Via::one(path),
                        passed: false,
                    });
                }
            }
            for data in body.basic_blocks.iter() {
                for stmt in &data.statements {
                    if let StatementKind::Assign(assign) = &stmt.kind
                        && let Rvalue::Aggregate(kind, _) = &assign.1
                        && let AggregateKind::Closure(nested, _)
                        | AggregateKind::Coroutine(nested, _)
                        | AggregateKind::CoroutineClosure(nested, _) = **kind
                    {
                        bodies.push((nested, root));
                    }
                    // A write through a reference or pointer: to what, the expansion does not
                    // say (a captured local of an `async fn` is one too: conservative).
                    if let StatementKind::Assign(assign) = &stmt.kind
                        && assign.0.is_indirect()
                        && let Some(at) = invocation(tcx, root, stmt.source_info.span)
                    {
                        entry(&mut macros, at).block("a write through a reference");
                    }
                }
                let terminator = data.terminator();
                if let TerminatorKind::InlineAsm { .. } = &terminator.kind
                    && let Some(at) = invocation(tcx, root, terminator.source_info.span)
                {
                    entry(&mut macros, at).block("inline assembly");
                }
                let TerminatorKind::Call {
                    func,
                    args,
                    fn_span,
                    ..
                } = &terminator.kind
                else {
                    continue;
                };
                let Some((callee, gargs)) = func.const_fn_def() else {
                    if let Some(at) = invocation(tcx, root, *fn_span) {
                        entry(&mut macros, at).block("a call through a function pointer");
                    }
                    continue;
                };
                if tcx.crate_name(callee.krate).as_str() == "psync" {
                    continue;
                }
                // A call the expansion of a macro written in the function makes: the macro's.
                if fn_span.from_expansion() {
                    if let Some(at) = invocation(tcx, root, *fn_span) {
                        let args: Vec<&Operand<'tcx>> = args.iter().map(|a| &a.node).collect();
                        let one =
                            self.call_effects(body, typing_env, callee, gargs, &args, *fn_span);
                        let m = entry(&mut macros, at);
                        // An argument of a call in the expansion is not one of the invocation's:
                        // the effect is on whatever that argument is (`TICKS.fetch_add(..)`
                        // writes some state).
                        m.effects.extend(one.effects.into_iter().map(|l| Effect {
                            arg: None,
                            ..l.effect
                        }));
                        m.panics |= one.panics;
                        m.opaque |= !one.opaque.is_empty();
                        for d in one.deferred {
                            if !m.deferred.contains(&d) {
                                m.deferred.push(d);
                            }
                        }
                    }
                    continue;
                }
                let Some(site) = site_key(tcx, *fn_span) else {
                    continue;
                };
                let args: Vec<&Operand<'tcx>> = args.iter().map(|a| &a.node).collect();
                let one = self.call_effects(body, typing_env, callee, gargs, &args, *fn_span);
                let name = tcx
                    .opt_item_name(callee)
                    .map(|n| n.to_string())
                    .unwrap_or_default();
                out.insert(
                    site,
                    CallFact {
                        callee: display_path(tcx, callee),
                        name,
                        effects: one.effects.into_iter().map(|l| l.effect).collect(),
                        panics: one.panics,
                        deferred: one.deferred,
                        opaque: !one.opaque.is_empty(),
                    },
                );
            }
        }
        // Macro invocations, at the start of each (its name's first character), unless a call
        // fact holds that key: the macro then has none, and stays unknown to the macro.
        for (site, m) in macros {
            out.entry(site).or_insert(CallFact {
                callee: format!("macro {}!", m.name),
                name: format!("{}!", m.name),
                effects: m.effects,
                panics: m.panics,
                deferred: m.deferred,
                opaque: m.opaque || m.blocked.is_some(),
            });
        }
        out
    }

    /// The dependence graph of every annotated function and local `async fn`, and of the closures
    /// and async blocks in them: their calls with effects (or into this crate) and their awaits,
    /// each with the branches that decide whether it runs.
    fn pdg(&mut self) -> psync_check::pdg::CratePdg {
        let tcx = self.tcx;
        let mut bodies = self.annotated();
        for owner in tcx.hir_body_owners() {
            let d = owner.to_def_id();
            if matches!(tcx.def_kind(d), DefKind::Fn | DefKind::AssocFn)
                && tcx.asyncness(d).is_async()
            {
                bodies.push(d);
            }
        }
        let mut seen = HashSet::new();
        let mut functions = Vec::new();
        while let Some(def_id) = bodies.pop() {
            if !seen.insert(def_id) || !self.has_body(def_id) {
                continue;
            }
            let body = tcx.optimized_mir(def_id);
            for data in body.basic_blocks.iter() {
                for stmt in &data.statements {
                    if let StatementKind::Assign(assign) = &stmt.kind
                        && let Rvalue::Aggregate(kind, _) = &assign.1
                        && let AggregateKind::Closure(nested, _)
                        | AggregateKind::Coroutine(nested, _)
                        | AggregateKind::CoroutineClosure(nested, _) = **kind
                    {
                        bodies.push(nested);
                    }
                }
            }
            let mut f = self.body_pdg(def_id, body);
            // What the macro made concurrent here, by the bodies whose graphs follow.
            let (levels, prefixes) = markers(tcx, def_id);
            let name = |d: DefId| {
                if tcx.is_closure_like(d) {
                    tcx.def_path_str(d)
                } else {
                    display_path(tcx, d)
                }
            };
            f.joins = levels
                .into_iter()
                .map(|(level, chains)| psync_check::pdg::PdgJoin {
                    level,
                    chains: chains
                        .iter()
                        .map(|c| psync_check::pdg::PdgChain {
                            path: name(c.body),
                            first: c.order,
                            last: c.last,
                            exits: c.exits,
                            speculate: c.spec,
                            independent: c.indep,
                            sync: c.sync,
                        })
                        .collect(),
                })
                .collect();
            f.prefetches = prefixes
                .iter()
                .map(|p| psync_check::pdg::PdgPrefetch {
                    path: name(p.body),
                    terminates: p.terminates,
                    speculate: p.spec,
                })
                .collect();
            if !f.nodes.is_empty() || !f.joins.is_empty() || !f.prefetches.is_empty() {
                functions.push(f);
            }
        }
        functions.sort_by(|a, b| a.path.cmp(&b.path));
        psync_check::pdg::CratePdg {
            crate_name: tcx.crate_name(LOCAL_CRATE).to_string(),
            functions,
            entries: self.entries(),
        }
    }

    /// The crate's entry points: `main`, and every local function or closure handed to a web
    /// framework's registering call (axum's `get(h)`, `MethodRouter::post(h)`, ...; actix-web's
    /// `to(h)`, which its `#[get("/x")]` macros also expand to), with the route a string literal
    /// gives it. axum names the route downstream (`.route("/x", get(h))`), actix-web upstream
    /// (`Resource::new("/x")...to(h)`) or downstream (`.route("/x", web::get().to(h))`): both
    /// directions are followed through the framework's own calls.
    fn entries(&self) -> Vec<psync_check::pdg::PdgEntry> {
        const AXUM: &[&str] = &[
            "get", "post", "put", "delete", "patch", "head", "options", "trace", "connect", "any",
        ];
        let tcx = self.tcx;
        let line = |span: Span| {
            tcx.sess
                .source_map()
                .lookup_char_pos(span.source_callsite().lo())
                .line
        };
        let mut out = Vec::new();
        // A build script's `main` runs at build time, not when the program does.
        let build_script = tcx
            .crate_name(LOCAL_CRATE)
            .as_str()
            .starts_with("build_script_");
        if let Some((main, _)) = tcx.entry_fn(())
            && !build_script
        {
            out.push(psync_check::pdg::PdgEntry {
                framework: "main".into(),
                handler: display_path(tcx, main),
                line: line(tcx.def_span(main)),
                ..Default::default()
            });
        }
        for owner in tcx.hir_body_owners() {
            let d = owner.to_def_id();
            if !self.has_body(d) {
                continue;
            }
            let body = tcx.optimized_mir(d);
            // Every call to a crate's function: its callee, crate, arguments and destination.
            struct Call<'a, 'tcx> {
                callee: DefId,
                krate: String,
                args: Vec<&'a Operand<'tcx>>,
                dest: mir::Local,
                span: Span,
            }
            let mut calls: Vec<Call<'_, 'tcx>> = Vec::new();
            // `_7 = move _5`: what a local's value moves on to.
            let mut moves: HashMap<mir::Local, Vec<mir::Local>> = HashMap::new();
            // `_3 = const "/users"`: the string a local holds, when a literal is put in it.
            let mut strings: HashMap<mir::Local, String> = HashMap::new();
            for data in body.basic_blocks.iter() {
                for stmt in &data.statements {
                    if let StatementKind::Assign(assign) = &stmt.kind
                        && let Rvalue::Use(op @ Operand::Constant(_), ..) = &assign.1
                        && assign.0.projection.is_empty()
                        && let Some(text) = self.string_constant(op)
                    {
                        strings.insert(assign.0.local, text);
                    }
                    if let StatementKind::Assign(assign) = &stmt.kind
                        && let Rvalue::Use(Operand::Move(p) | Operand::Copy(p), ..) = &assign.1
                        && p.projection.is_empty()
                        && assign.0.projection.is_empty()
                    {
                        moves.entry(p.local).or_default().push(assign.0.local);
                    }
                }
                if let TerminatorKind::Call {
                    func,
                    args,
                    destination,
                    fn_span,
                    ..
                } = &data.terminator().kind
                    && let Some((callee, _)) = func.const_fn_def()
                {
                    calls.push(Call {
                        callee,
                        krate: tcx.crate_name(callee.krate).to_string(),
                        args: args.iter().map(|a| &a.node).collect(),
                        dest: destination.local,
                        span: *fn_span,
                    });
                }
            }
            let local_of = |op: &Operand<'tcx>| match op {
                Operand::Move(p) | Operand::Copy(p) if p.projection.is_empty() => Some(p.local),
                _ => None,
            };
            let literal = |c: &Call<'_, 'tcx>| {
                c.args.iter().find_map(|a| {
                    self.string_constant(a)
                        .or_else(|| local_of(a).and_then(|l| strings.get(&l).cloned()))
                })
            };
            // Downstream: the calls the value of `local` reaches, through moves and the
            // framework's calls, until one named `route` with a literal path.
            let downstream = |from: mir::Local, fw: &str| -> Option<String> {
                let mut todo = vec![from];
                let mut seen = HashSet::new();
                while let Some(l) = todo.pop() {
                    if !seen.insert(l) || seen.len() > 32 {
                        continue;
                    }
                    todo.extend(moves.get(&l).into_iter().flatten().copied());
                    for c in calls.iter().filter(|c| c.krate == fw) {
                        if !c.args.iter().any(|a| local_of(a) == Some(l)) {
                            continue;
                        }
                        let name = tcx.item_name(c.callee);
                        if matches!(name.as_str(), "route" | "resource" | "route_service")
                            && let Some(r) = literal(c)
                        {
                            return Some(r);
                        }
                        todo.push(c.dest);
                    }
                }
                None
            };
            // Upstream: the receiver's value, through the framework's calls, back to one that
            // names a path (`Resource::new("/x")`, `web::resource("/x")`, `web::scope("/x")`).
            let upstream = |from: mir::Local, fw: &str| -> Option<String> {
                let mut todo = vec![from];
                let mut seen = HashSet::new();
                while let Some(l) = todo.pop() {
                    if !seen.insert(l) || seen.len() > 32 {
                        continue;
                    }
                    for (src, dsts) in &moves {
                        if dsts.contains(&l) {
                            todo.push(*src);
                        }
                    }
                    for c in calls.iter().filter(|c| c.krate == fw && c.dest == l) {
                        let name = tcx.item_name(c.callee);
                        if matches!(name.as_str(), "new" | "resource" | "scope")
                            && let Some(r) = literal(c)
                        {
                            return Some(r);
                        }
                        if let Some(recv) = c.args.first().and_then(|a| local_of(a)) {
                            todo.push(recv);
                        }
                    }
                }
                None
            };
            for c in &calls {
                let method = tcx.item_name(c.callee).to_string();
                let registers = match c.krate.as_str() {
                    "axum" => AXUM.contains(&method.as_str()),
                    "actix_web" => method == "to",
                    _ => false,
                };
                if !registers {
                    continue;
                }
                for a in &c.args {
                    let handler = match a.ty(body, tcx).kind() {
                        ty::FnDef(h, _) | ty::Closure(h, _) if h.is_local() => *h,
                        _ => continue,
                    };
                    let route = downstream(c.dest, &c.krate)
                        .or_else(|| {
                            c.args
                                .first()
                                .and_then(|r| local_of(r))
                                .and_then(|r| upstream(r, &c.krate))
                        })
                        .unwrap_or_default();
                    out.push(psync_check::pdg::PdgEntry {
                        framework: c.krate.clone(),
                        method: method.clone(),
                        route,
                        handler: if tcx.is_closure_like(handler) {
                            tcx.def_path_str(handler)
                        } else {
                            display_path(tcx, handler)
                        },
                        line: line(tcx.def_span(handler)),
                        registered_at: line(c.span),
                    });
                }
            }
        }
        out.sort_by(|a, b| (a.registered_at, &a.handler).cmp(&(b.registered_at, &b.handler)));
        out.dedup();
        out
    }

    #[allow(clippy::too_many_lines)]
    fn body_pdg(&mut self, def_id: DefId, body: &'tcx mir::Body<'tcx>) -> psync_check::pdg::FnPdg {
        use psync_check::pdg::{Cfg, FnPdg, PdgBranch, PdgNode, control_dependence};
        let tcx = self.tcx;
        let typing_env = TypingEnv::post_analysis(tcx, def_id);
        let held = Held::new(tcx, def_id, body, |op| self.string_constant(op));
        let blocks = &body.basic_blocks;
        let line = |span: Span| {
            let span = span.source_callsite();
            tcx.sess.source_map().lookup_char_pos(span.lo()).line
        };
        // Is `place` the coroutine's own state, `*_1` (or `*(_1.0)`, through a `Pin`)?
        let state = |place: &mir::Place<'tcx>| {
            place.local.as_usize() == 1
                || {
                    // `_7 = copy (_1.0)` then `(*_7)`: follow the copy in the first block.
                    blocks[mir::START_BLOCK].statements.iter().any(|st| {
                matches!(&st.kind, StatementKind::Assign(a)
                    if a.0.local == place.local
                        && matches!(&a.1, Rvalue::Use(Operand::Copy(p) | Operand::Move(p), ..) if p.local.as_usize() == 1))
            })
                }
        };
        // A suspended coroutine resumes through a switch on its state in the first block. Undo
        // that: the switch is not a branch, and each suspension (`state = k; return`) continues
        // at the block the switch sends state `k` to.
        let mut dispatch: HashMap<u128, mir::BasicBlock> = HashMap::new();
        if tcx.is_coroutine(def_id)
            && let TerminatorKind::SwitchInt { discr, targets } =
                &blocks[mir::START_BLOCK].terminator().kind
            && let Some(local) = discr.place().map(|p| p.local)
            && blocks[mir::START_BLOCK].statements.iter().any(|st| {
                matches!(&st.kind, StatementKind::Assign(a)
                    if a.0.local == local && matches!(&a.1, Rvalue::Discriminant(p) if state(p)))
            })
        {
            dispatch = targets.iter().collect();
        }
        let suspends_to = |b: mir::BasicBlock| -> Option<mir::BasicBlock> {
            let data = &blocks[b];
            if !matches!(data.terminator().kind, TerminatorKind::Return) {
                return None;
            }
            data.statements.iter().rev().find_map(|st| match &st.kind {
                StatementKind::SetDiscriminant {
                    place,
                    variant_index,
                } if state(place) => {
                    let v = variant_index.as_u32() as u128;
                    (v >= 3).then(|| dispatch.get(&v).copied()).flatten()
                }
                _ => None,
            })
        };
        // What a switch tests, and the label of each of its values.
        let switch = |b: mir::BasicBlock| -> Option<(String, Labels<'_>)> {
            let data = &blocks[b];
            let TerminatorKind::SwitchInt { discr, .. } = &data.terminator().kind else {
                return None;
            };
            let local = discr.place().map(|p| p.local);
            let of = local.and_then(|l| {
                data.statements.iter().rev().find_map(|st| match &st.kind {
                    StatementKind::Assign(a) if a.0.local == l => match &a.1 {
                        Rvalue::Discriminant(p) => Some(p.ty(&body.local_decls, tcx).ty),
                        _ => None,
                    },
                    _ => None,
                })
            });
            // `x?`: continues when it holds a value, leaves when it holds an error.
            if data
                .terminator()
                .source_info
                .span
                .is_desugaring(rustc_span::DesugaringKind::QuestionMark)
                && of.is_some_and(|t| {
                    matches!(t.kind(), ty::Adt(adt, _) if tcx.item_name(adt.did()).as_str() == "ControlFlow")
                })
            {
                return Some((
                    "`?`".into(),
                    Box::new(|v| match v {
                        Some(0) => "ok".into(),
                        _ => "exits".into(),
                    }),
                ));
            }
            match of.map(|t| t.kind()) {
                Some(ty::Adt(adt, _)) if adt.is_enum() => {
                    let adt = *adt;
                    let name = tcx.item_name(adt.did()).to_string();
                    Some((
                        format!("match on `{name}`"),
                        Box::new(move |v| match v {
                            Some(v) => adt
                                .discriminants(tcx)
                                .find(|(_, d)| d.val == v)
                                .map(|(i, _)| adt.variant(i).name.to_string())
                                .unwrap_or_else(|| v.to_string()),
                            None => "otherwise".into(),
                        }),
                    ))
                }
                _ if discr.ty(&body.local_decls, tcx).is_bool() => Some((
                    "if".into(),
                    Box::new(|v| match v {
                        Some(0) => "false".into(),
                        Some(_) | None => "true".into(),
                    }),
                )),
                _ => Some((
                    "switch".into(),
                    Box::new(|v| v.map_or("otherwise".into(), |v| v.to_string())),
                )),
            }
        };
        let mut cfg = Cfg {
            succ: vec![Vec::new(); blocks.len()],
        };
        for (b, data) in blocks.iter_enumerated() {
            if data.is_cleanup {
                continue;
            }
            let succ = &mut cfg.succ[b.as_usize()];
            if b == mir::START_BLOCK && !dispatch.is_empty() {
                if let Some(start) = dispatch.get(&0) {
                    succ.push((start.as_usize(), String::new()));
                }
                continue;
            }
            if let Some(resume) = suspends_to(b) {
                succ.push((resume.as_usize(), String::new()));
                continue;
            }
            // `.await` polls in a loop until `Ready`; that loop is not a branch of the program.
            if let TerminatorKind::SwitchInt { targets, .. } = &data.terminator().kind
                && data
                    .terminator()
                    .source_info
                    .span
                    .is_desugaring(rustc_span::DesugaringKind::Await)
                && let Some((test, _)) = switch(b)
                && test == "match on `Poll`"
            {
                if let Some(ready) = targets.iter().find(|(v, _)| *v == 0).map(|(_, t)| t) {
                    succ.push((ready.as_usize(), String::new()));
                }
                continue;
            }
            if let TerminatorKind::SwitchInt { targets, .. } = &data.terminator().kind
                && let Some((_, label)) = switch(b)
            {
                let mut by_target: Vec<(usize, Vec<String>)> = Vec::new();
                let all = targets
                    .iter()
                    .map(|(v, t)| (Some(v), t))
                    .chain([(None, targets.otherwise())]);
                for (v, t) in all {
                    if blocks[t].is_cleanup {
                        continue;
                    }
                    match by_target.iter_mut().find(|(x, _)| *x == t.as_usize()) {
                        Some((_, ls)) => ls.push(label(v)),
                        None => by_target.push((t.as_usize(), vec![label(v)])),
                    }
                }
                succ.extend(by_target.into_iter().map(|(t, ls)| (t, ls.join(" | "))));
                continue;
            }
            for t in data.terminator().successors() {
                if !blocks[t].is_cleanup && !succ.iter().any(|(x, _)| *x == t.as_usize()) {
                    succ.push((t.as_usize(), String::new()));
                }
            }
        }
        let guards = control_dependence(&cfg);
        let mut nodes = Vec::new();
        for (b, data) in blocks.iter_enumerated() {
            if data.is_cleanup || guards.get(b.as_usize()).is_none() {
                continue;
            }
            let terminator = data.terminator();
            let (kind, callee, effects) = if suspends_to(b).is_some() {
                ("await", String::new(), Vec::new())
            } else if let TerminatorKind::Call {
                func,
                args,
                fn_span,
                ..
            } = &terminator.kind
                && let Some((callee, gargs)) = func.const_fn_def()
                && !fn_span.from_expansion()
                && tcx.crate_name(callee.krate).as_str() != "psync"
            {
                let args: Vec<&Operand<'tcx>> = args.iter().map(|a| &a.node).collect();
                let mut one = Summary::default();
                // In terms of this body's parameters (a closure's or async block's: its captures).
                let srcs: Vec<Src> = args
                    .iter()
                    .map(|a| held.of(a, |c| self.string_constant(c)))
                    .collect();
                self.call(
                    &mut one,
                    None,
                    typing_env,
                    callee,
                    gargs,
                    &args,
                    &srcs,
                    None,
                    *fn_span,
                    &[],
                    &[],
                );
                if one.effects.is_empty() && !callee.is_local() {
                    continue;
                }
                let effects = one
                    .effects
                    .iter()
                    .map(|l| match l.effect.arg {
                        Some(k) => format!("{} (parameter {k})", l.effect.describe()),
                        None => l.effect.describe(),
                    })
                    .collect();
                ("call", display_path(tcx, callee), effects)
            } else {
                continue;
            };
            // An await is reached through its poll loop, which is not a branch: it runs when the
            // poll before it runs.
            let mut at = b;
            if kind == "await" {
                for _ in 0..16 {
                    match blocks.predecessors()[at].as_slice() {
                        [p] => {
                            at = *p;
                            if matches!(
                                blocks[at].terminator().kind,
                                TerminatorKind::SwitchInt { .. }
                            ) {
                                break;
                            }
                        }
                        _ => break,
                    }
                }
            }
            nodes.push(PdgNode {
                block: b.as_usize(),
                line: line(terminator.source_info.span),
                kind: kind.into(),
                callee,
                effects,
                guards: guards[at.as_usize()].clone(),
                uses: Vec::new(),
            });
        }
        // Data edges: which calls' results each value holds, through assignments, borrows, moves,
        // slots kept across awaits and calls that are not points (`?`, `unwrap`, `into_future`),
        // flow-insensitively.
        let points: HashSet<usize> = nodes
            .iter()
            .filter(|n| n.kind == "call")
            .map(|n| n.block)
            .collect();
        let base = |p: &mir::Place<'tcx>| held.root(p).unwrap_or(Root::Local(p.local));
        let of_op = |op: &Operand<'tcx>| match op {
            Operand::Copy(p) | Operand::Move(p) => Some(base(p)),
            _ => None,
        };
        let rvalue_roots = |rv: &Rvalue<'tcx>| -> Vec<Root> {
            match rv {
                Rvalue::Use(op, ..)
                | Rvalue::Cast(_, op, _)
                | Rvalue::UnaryOp(_, op)
                | Rvalue::Repeat(op, _) => of_op(op).into_iter().collect(),
                Rvalue::Ref(_, _, p)
                | Rvalue::CopyForDeref(p)
                | Rvalue::Discriminant(p)
                | Rvalue::RawPtr(_, p) => vec![base(p)],
                Rvalue::BinaryOp(_, ops) => {
                    [&ops.0, &ops.1].into_iter().filter_map(of_op).collect()
                }
                Rvalue::Aggregate(_, ops) => ops.iter().filter_map(of_op).collect(),
                _ => Vec::new(),
            }
        };
        type Holds = HashMap<Root, std::collections::BTreeSet<usize>>;
        let mut holds: Holds = HashMap::new();
        let add = |holds: &mut Holds, dst: Root, from: Vec<usize>| -> bool {
            let set = holds.entry(dst).or_default();
            let mut changed = false;
            for f in from {
                changed |= set.insert(f);
            }
            changed
        };
        let held_by = |holds: &Holds, roots: &[Root]| -> Vec<usize> {
            roots
                .iter()
                .flat_map(|r| holds.get(r).into_iter().flatten().copied())
                .collect()
        };
        for _ in 0..64 {
            let mut changed = false;
            for (b, data) in blocks.iter_enumerated() {
                if data.is_cleanup {
                    continue;
                }
                for st in &data.statements {
                    if let StatementKind::Assign(a) = &st.kind {
                        let from = held_by(&holds, &rvalue_roots(&a.1));
                        changed |= add(&mut holds, base(&a.0), from);
                    }
                }
                if let TerminatorKind::Call {
                    args, destination, ..
                } = &data.terminator().kind
                {
                    let from = if points.contains(&b.as_usize()) {
                        vec![b.as_usize()]
                    } else {
                        let roots: Vec<Root> = args.iter().filter_map(|a| of_op(&a.node)).collect();
                        held_by(&holds, &roots)
                    };
                    changed |= add(&mut holds, base(destination), from);
                }
            }
            if !changed {
                break;
            }
        }
        let uses_of = |roots: &[Root], own: Option<usize>| -> Vec<usize> {
            let mut out: Vec<usize> = held_by(&holds, roots)
                .into_iter()
                .filter(|b| Some(*b) != own)
                .collect();
            out.sort_unstable();
            out.dedup();
            out
        };
        for n in &mut nodes {
            if n.kind != "call" {
                continue;
            }
            let bb = mir::BasicBlock::from_usize(n.block);
            if let TerminatorKind::Call { args, .. } = &blocks[bb].terminator().kind {
                let roots: Vec<Root> = args.iter().filter_map(|a| of_op(&a.node)).collect();
                n.uses = uses_of(&roots, Some(n.block));
            }
        }
        let mut branches: Vec<PdgBranch> = Vec::new();
        for n in &nodes {
            for g in &n.guards {
                if branches.iter().any(|x| x.block == g.branch) {
                    continue;
                }
                let bb = mir::BasicBlock::from_usize(g.branch);
                // The calls whose results the switched value holds.
                let roots: Vec<Root> = match &blocks[bb].terminator().kind {
                    TerminatorKind::SwitchInt { discr, .. } => of_op(discr).into_iter().collect(),
                    _ => Vec::new(),
                };
                branches.push(PdgBranch {
                    block: g.branch,
                    line: line(blocks[bb].terminator().source_info.span),
                    uses: uses_of(&roots, None),
                    test: switch(bb)
                        .map(|(t, _)| t)
                        .unwrap_or_else(|| "branch".into()),
                });
            }
        }
        branches.sort_by_key(|b| b.block);
        nodes.sort_by_key(|n| (n.line, n.block));
        // `select!` and `join!`: an await whose code a macro of that name wrote. The calls the
        // user wrote inside the macro's call either build its futures, and run before the await,
        // or are handlers, and run only after it: no path from the start reaches them around it.
        let mut selects: Vec<psync_check::pdg::PdgSelect> = Vec::new();
        for (b, data) in blocks.iter_enumerated() {
            if data.is_cleanup || suspends_to(b).is_none() {
                continue;
            }
            let Some((name, call_site)) = awaiting_macro(data.terminator().source_info.span) else {
                continue;
            };
            if selects
                .iter()
                .any(|x| x.line == line(call_site) && x.name == name)
            {
                continue;
            }
            // The await is its whole poll loop: a poll that is `Ready` at once never yields. Every
            // block of this `.await` (its desugaring, inside this macro's call) is cut.
            let this_await = |bb: mir::BasicBlock| {
                let span = blocks[bb].terminator().source_info.span;
                span.is_desugaring(rustc_span::DesugaringKind::Await)
                    && awaiting_macro(span).is_some_and(|(_, c)| c == call_site)
            };
            let mut seen = vec![false; cfg.succ.len()];
            let mut stack = vec![mir::START_BLOCK.as_usize()];
            while let Some(n) = stack.pop() {
                let bb = mir::BasicBlock::from_usize(n);
                if n == b.as_usize() || this_await(bb) || std::mem::replace(&mut seen[n], true) {
                    continue;
                }
                stack.extend(cfg.succ[n].iter().map(|(t, _)| *t));
            }
            let (mut futures, mut handlers) = (Vec::new(), Vec::new());
            for n in nodes.iter().filter(|n| n.kind == "call") {
                let span = blocks[mir::BasicBlock::from_usize(n.block)]
                    .terminator()
                    .source_info
                    .span;
                if span.from_expansion() || !call_site.contains(span) {
                    continue;
                }
                if seen[n.block] {
                    futures.push(n.block);
                } else {
                    handlers.push(n.block);
                }
            }
            selects.push(psync_check::pdg::PdgSelect {
                name,
                line: line(call_site),
                at: b.as_usize(),
                futures,
                handlers,
            });
        }
        // Loops: how often each body runs, what runs in it, and where it is left.
        let natural = psync_check::pdg::natural_loops(&cfg, mir::START_BLOCK.as_usize());
        let mut loops = Vec::new();
        for (k, l) in natural.iter().enumerate() {
            let inside_loop = |b: usize| l.blocks.binary_search(&b).is_ok();
            // `for x in it` calls `Iterator::next` on `it` in the loop: once per item.
            let next = l.blocks.iter().find_map(|&b| {
                let bb = mir::BasicBlock::from_usize(b);
                let TerminatorKind::Call { func, fn_span, .. } = &blocks[bb].terminator().kind
                else {
                    return None;
                };
                let (callee, gargs) = func.const_fn_def()?;
                let is_next = tcx.item_name(callee).as_str() == "next"
                    && tcx
                        .trait_of_assoc(callee)
                        .is_some_and(|t| tcx.is_diagnostic_item(rustc_span::sym::Iterator, t));
                is_next.then(|| (gargs.type_at(0).peel_refs().to_string(), line(*fn_span)))
            });
            let header_line = line(
                blocks[mir::BasicBlock::from_usize(l.header)]
                    .terminator()
                    .source_info
                    .span,
            );
            let mut exits = Vec::new();
            for &b in &l.blocks {
                if cfg.succ[b].len() < 2 {
                    continue;
                }
                for (t, label) in &cfg.succ[b] {
                    // An edge to `unreachable` (a match's impossible `otherwise`) leaves nothing.
                    let dead = matches!(
                        blocks[mir::BasicBlock::from_usize(*t)].terminator().kind,
                        TerminatorKind::Unreachable
                    );
                    let g = psync_check::pdg::Guard {
                        branch: b,
                        label: label.clone(),
                    };
                    if !inside_loop(*t) && !dead && !exits.contains(&g) {
                        exits.push(g);
                    }
                }
            }
            // The innermost loop around this one: the smallest earlier loop holding its header.
            let inside = natural[..k]
                .iter()
                .rev()
                .find(|o| o.blocks.binary_search(&l.header).is_ok())
                .map(|o| o.header);
            loops.push(psync_check::pdg::PdgLoop {
                header: l.header,
                line: next.as_ref().map_or(header_line, |(_, ln)| *ln),
                per_item_of: next.map(|(t, _)| t).unwrap_or_default(),
                nodes: nodes
                    .iter()
                    .filter(|n| inside_loop(n.block))
                    .map(|n| n.block)
                    .collect(),
                exits,
                inside,
            });
        }
        FnPdg {
            path: if tcx.is_closure_like(def_id) {
                tcx.def_path_str(def_id)
            } else {
                display_path(tcx, def_id)
            },
            nodes,
            branches,
            joins: Vec::new(),
            prefetches: Vec::new(),
            loops,
            selects,
        }
    }

    /// Write the summaries of every local function for crates that depend on this one.
    pub fn write_summaries(&mut self) {
        let Some(dir) = self.summary_dir.clone() else {
            return;
        };
        let tcx = self.tcx;
        let mut out = CrateSummaries {
            crate_name: tcx.crate_name(LOCAL_CRATE).to_string(),
            crate_id: format!("{:?}", tcx.stable_crate_id(LOCAL_CRATE)),
            library: self.library,
            ..Default::default()
        };
        let owners: Vec<LocalDefId> = tcx.hir_body_owners().collect();
        for owner in owners {
            let def_id = owner.to_def_id();
            if !matches!(tcx.def_kind(def_id), DefKind::Fn | DefKind::AssocFn) {
                continue;
            }
            let key = format!("{:?}", tcx.def_path_hash(def_id));
            // Methods implementing a trait method, for the link step's resolution of `dyn` calls.
            if tcx.def_kind(def_id) == DefKind::AssocFn
                && let Some(trait_item) = tcx.associated_item(def_id).trait_item_def_id()
                && !OPAQUE_STD.contains(&tcx.crate_name(trait_item.krate).as_str())
            {
                out.impls
                    .entry(format!("{:?}", tcx.def_path_hash(trait_item)))
                    .or_default()
                    .push(key.clone());
            }
            // A provided method (a trait's default body) runs for every implementation that does
            // not override it, and those leave no method of their own to record: the default
            // body is an implementation of itself.
            if tcx.def_kind(def_id) == DefKind::AssocFn && tcx.trait_of_assoc(def_id).is_some() {
                out.impls.entry(key.clone()).or_default().push(key.clone());
            }
            let s = self.summarize(def_id);
            if s.effects.is_empty() && s.opaque.is_empty() && !s.panics && s.deferred.is_empty() {
                continue;
            }
            out.functions.insert(
                key,
                FnSummary {
                    path: display_path(tcx, def_id),
                    effects: s.effects.iter().map(|l| l.effect.clone()).collect(),
                    opaque: s.opaque.clone(),
                    panics: s.panics,
                    deferred: s.deferred.clone(),
                },
            );
        }
        out.calls = self.call_facts();
        let _ = std::fs::create_dir_all(&dir);
        let name = summary_name(tcx, LOCAL_CRATE);
        // Cargo's mark that this crate is a library, for the crates that call it: no mark, the
        // user's code (see `is_registry`).
        let mark = dir.join(format!("{name}.library"));
        if self.library {
            let _ = std::fs::write(&mark, "");
        } else {
            let _ = std::fs::remove_file(&mark);
        }
        if let Ok(json) = out.to_json() {
            let _ = std::fs::write(dir.join(format!("{name}.json")), json);
        }
        // Next to the summaries: `target/psync/pdg`, for `cargo psync pdg`.
        if let Some(parent) = dir.parent() {
            let pdg = self.pdg();
            let pdg_dir = parent.join("pdg");
            let _ = std::fs::create_dir_all(&pdg_dir);
            let file = pdg_dir.join(format!(
                "{}-{:?}.json",
                pdg.crate_name,
                tcx.stable_crate_id(LOCAL_CRATE)
            ));
            if let Ok(json) = serde_json::to_string(&pdg) {
                let _ = std::fs::write(file, json);
            }
        }
    }
}

/// The absolute path of the file `span` is in, when it is a file on disk.
fn source_file(tcx: TyCtxt<'_>, span: Span) -> Option<String> {
    let pos = tcx.sess.source_map().lookup_byte_offset(span.lo());
    let rustc_span::FileName::Real(real) = &pos.sf.name else {
        return None;
    };
    let path = real.local_path()?;
    let file = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    Some(file.display().to_string())
}

/// Insert `#[psync::seq]` before the statement containing `span` (or, for a loop prefix, before
/// the `for` loop around it), on its own line with the statement's indentation.
fn seq_fix(tcx: TyCtxt<'_>, span: Span, enclosing_loop: bool) -> Option<psync_check::Fix> {
    let sm = tcx.sess.source_map();
    let pos = sm.lookup_byte_offset(span.lo());
    let src = pos.sf.src.as_ref()?;
    let rustc_span::FileName::Real(real) = &pos.sf.name else {
        return None;
    };
    let path = real.local_path()?;
    let file = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let bytes = src.as_bytes();
    let mut at = pos.pos.0 as usize;
    // Walk back to the start of the statement: the previous `;`, `{` or `}` outside brackets.
    let mut depth = 0i32;
    let start = loop {
        if at == 0 {
            break 0;
        }
        at -= 1;
        match bytes[at] {
            b')' | b']' => depth += 1,
            // A span that starts inside a call's arguments (`f(&d)` at `&d`): its own opening
            // bracket is passed, not matched.
            b'(' | b'[' => depth = (depth - 1).max(0),
            b'}' if depth == 0 => break at + 1,
            b'{' | b';' if depth == 0 => break at + 1,
            b'}' => depth += 1,
            b'{' => depth -= 1,
            _ => {}
        }
    };
    let mut start = start;
    // For a loop, the statement found is inside the body: continue to the `for` that opens it.
    if enclosing_loop {
        let before = &src[..start];
        let header = before.rfind("for ")?;
        start = before[..header].rfind('\n').map_or(0, |i| i + 1);
    }
    while start < bytes.len() && bytes[start].is_ascii_whitespace() {
        start += 1;
    }
    let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
    let indent: String = src[line_start..start]
        .chars()
        .take_while(|c| c.is_whitespace())
        .collect();
    Some(psync_check::Fix {
        file: file.display().to_string(),
        offset: start,
        insert: format!("#[psync::seq]\n{indent}"),
    })
}

/// What psync knows of one macro invocation's expansion, for its call fact.
#[derive(Default)]
struct MacroFact {
    name: String,
    effects: Vec<Effect>,
    panics: bool,
    deferred: Vec<String>,
    opaque: bool,
    /// Why it may do more than its calls show (an exit, an await, a write through a pointer):
    /// its fact is then opaque.
    blocked: Option<&'static str>,
}

impl MacroFact {
    fn block(&mut self, why: &'static str) {
        self.blocked.get_or_insert(why);
    }
}

fn entry(
    macros: &mut BTreeMap<String, MacroFact>,
    (site, name): (String, String),
) -> &mut MacroFact {
    let m = macros.entry(site).or_default();
    m.name = name;
    m
}

/// The invocation, written in the source of the annotated function `root`, of the macro whose
/// expansion made `span`: its site key and name. Only for a `macro_rules!` macro (or `macro`)
/// defined outside `root`: hygiene keeps its expansion from naming `root`'s locals, except
/// through the tokens it is given. A proc macro (any of a macros-only crate), a macro defined in
/// `root`'s body, std's and the compiler's built-in ones have none (they stay unknown).
fn invocation(tcx: TyCtxt<'_>, root: DefId, mut span: Span) -> Option<(String, String)> {
    for _ in 0..256 {
        if !span.from_expansion() {
            return None;
        }
        let data = span.ctxt().outer_expn_data();
        let call_site = data.call_site;
        if call_site.from_expansion() {
            span = call_site;
            continue;
        }
        let rustc_span::ExpnKind::Macro(rustc_span::MacroKind::Bang, name) = data.kind else {
            return None;
        };
        let def = data.macro_def_id?;
        if OPAQUE_STD.contains(&tcx.crate_name(def.krate).as_str()) {
            return None;
        }
        match def.as_local() {
            None if tcx.crate_dep_kind(def.krate).macros_only() => return None,
            None => {}
            Some(_) => {
                let local = root.as_local()?;
                let whole = tcx.hir_span_with_body(tcx.local_def_id_to_hir_id(local));
                if whole.contains(tcx.def_span(def)) {
                    return None;
                }
            }
        }
        if psync_generated(tcx, span) {
            return None;
        }
        return Some((site_key(tcx, call_site)?, name.to_string()));
    }
    None
}

/// The macro invocations in a body (`found`, each once per expression it made), with what in
/// their expansions may do more than calls: leave the function or a loop (`return`, `?`,
/// `break`, `continue`), wait (`.await`, `yield`), or run code from another file (`include!`).
struct ExpansionExits<'tcx> {
    tcx: TyCtxt<'tcx>,
    root: DefId,
    /// The invocation the expression being visited is in.
    within: Option<(String, String)>,
    found: Vec<((String, String), Option<&'static str>)>,
}

impl<'tcx> rustc_hir::intravisit::Visitor<'tcx> for ExpansionExits<'tcx> {
    fn visit_expr(&mut self, e: &'tcx rustc_hir::Expr<'tcx>) {
        use rustc_hir::{ExprKind, MatchSource};
        let at = invocation(self.tcx, self.root, e.span);
        let saved = self.within.clone();
        match &at {
            Some(at) => {
                let why = match e.kind {
                    ExprKind::Ret(_) | ExprKind::Become(_) => Some("`return`"),
                    ExprKind::Break(..) | ExprKind::Continue(_) => Some("`break` or `continue`"),
                    ExprKind::Yield(..) => Some("`yield` or `.await`"),
                    ExprKind::Match(_, _, MatchSource::TryDesugar(_)) => Some("`?`"),
                    ExprKind::Match(_, _, MatchSource::AwaitDesugar) => Some("`.await`"),
                    _ => None,
                };
                self.found.push((at.clone(), why));
                self.within = Some(at.clone());
            }
            // Source of the user's, in the expansion: the macro's arguments, or code from
            // another file (`include!`).
            None if !e.span.from_expansion() => {
                if let Some(w) = &self.within
                    && let Some(local) = self.root.as_local()
                    && !self
                        .tcx
                        .hir_span_with_body(self.tcx.local_def_id_to_hir_id(local))
                        .contains(e.span)
                {
                    self.found.push((w.clone(), Some("code from another file")));
                }
                self.within = None;
            }
            None => {}
        }
        rustc_hir::intravisit::walk_expr(self, e);
        self.within = saved;
    }
}

/// `/abs/path/file.rs:line:column` of a span's start (column counted in characters, from 1), the
/// key the macro computes from its tokens' spans.
fn site_key(tcx: TyCtxt<'_>, span: Span) -> Option<String> {
    let loc = tcx.sess.source_map().lookup_char_pos(span.lo());
    let rustc_span::FileName::Real(real) = &loc.file.name else {
        return None;
    };
    let path = real.local_path()?;
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    Some(format!("{}:{}:{}", path.display(), loc.line, loc.col.0 + 1))
}

/// Calls that panic on purpose: `panic!`, `assert!`, `unreachable!`, `todo!`, `unwrap`, `expect`.
fn panicking(krate: &str, path: &str, name: &str) -> bool {
    if !OPAQUE_STD.contains(&krate) {
        return false;
    }
    path.contains("::panicking::")
        || matches!(
            name,
            "begin_panic" | "panic_fmt" | "panic_display" | "assert_failed"
        )
        || ((path.contains("Option") || path.contains("Result"))
            && matches!(name, "unwrap" | "expect" | "unwrap_err" | "expect_err"))
}

/// Whether calling `def_id` returns a future: an `async fn`, or a function or method returning
/// `impl Future`, `Pin<Box<dyn Future>>` or a named future type. Like the macro, the driver reads
/// verbs only on awaited calls: `HashMap::insert` and `Serializer::append_pair` are not I/O.
fn returns_future(tcx: TyCtxt<'_>, def_id: DefId) -> bool {
    if !matches!(tcx.def_kind(def_id), DefKind::Fn | DefKind::AssocFn) {
        return false;
    }
    if tcx.asyncness(def_id).is_async() {
        return true;
    }
    let output = tcx.fn_sig(def_id).skip_binder().output().skip_binder();
    let shown = format!("{output:?}");
    shown.contains("Future") || shown.contains("Fut") || {
        // `impl Future` and named futures: ask whether the type implements `Future`.
        let future = tcx.lang_items().future_trait();
        future.is_some_and(|trait_id| {
            tcx.explicit_item_bounds(match output.kind() {
                ty::Alias(_, alias) => match alias.kind {
                    ty::AliasTyKind::Opaque { def_id } => def_id,
                    _ => return false,
                },
                _ => return false,
            })
            .skip_binder()
            .iter()
            .any(|(clause, _)| {
                clause
                    .as_trait_clause()
                    .is_some_and(|t| t.def_id() == trait_id)
            })
        })
    }
}

/// Whether `def_id` is defined in a published library (a crates.io or git package) rather than
/// in the user's code (the workspace and path dependencies).
///
/// Reading the user's code as a library is the unsafe direction: a library's summaries keep no
/// hidden state, no `dyn` calls of other crates' traits, no panics and no verbs, so effects would
/// be dropped. Reading a library as the user's code only costs time and memory. So a crate is a
/// library only when cargo marks it so ([`is_library_session`]), which each crate's driver run
/// records next to its summaries; a crate summarized without that mark is the user's. A crate
/// with no summary (a driver run outside cargo) falls back to where its source is.
pub(crate) fn is_registry(tcx: TyCtxt<'_>, def_id: DefId) -> bool {
    if def_id.is_local() {
        return *LOCAL_LIBRARY.get_or_init(|| {
            let file = tcx.sess.source_map().span_to_filename(tcx.def_span(def_id));
            is_library_session(tcx.sess, &format!("{file:?}"))
        });
    }
    if let Some(dir) = std::env::var_os(env::SUMMARIES).map(PathBuf::from) {
        let name = summary_name(tcx, def_id.krate);
        if dir.join(format!("{name}.json")).is_file() {
            return dir.join(format!("{name}.library")).is_file();
        }
    }
    let file = tcx.sess.source_map().span_to_filename(tcx.def_span(def_id));
    registry_path(&format!("{file:?}"))
}

/// The service a call into a library reads, by crate (`library:object_store`): its opacity, a
/// premise of what rests on it (psync-graph's `cert`).
const LIBRARY_SERVICE: &str = "library:";

/// The service that what runs after a send or spawn may reach, when its code is not seen
/// (`downstream of channel tokio::sync::mpsc`): of the external class, so it may be any database
/// or server the program uses.
const DOWNSTREAM: &str = "downstream of ";

/// The crate being compiled is a library: set once per driver run.
static LOCAL_LIBRARY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Whether the crate this session compiles is a published library. Only a crate cargo marks as
/// external three ways is one: the user did not select it (no `CARGO_PRIMARY_PACKAGE`), cargo
/// capped its lints (`--cap-lints allow`, which cargo passes to registry and git packages and
/// never to path ones), and cargo unpacked it (its `.cargo-ok`, in the package's directory or the
/// git checkout's). Any doubt leaves it the user's. Outside cargo, `source`'s path decides.
pub(crate) fn is_library_session(sess: &rustc_session::Session, source: &str) -> bool {
    if std::env::var_os("CARGO_PRIMARY_PACKAGE").is_some() {
        return false;
    }
    let Some(dir) = std::env::var_os("CARGO_MANIFEST_DIR") else {
        return registry_path(source);
    };
    let capped = sess.opts.lint_cap.is_some_and(|l| l.as_str() == "allow");
    capped
        && std::path::Path::new(&dir)
            .ancestors()
            .any(|a| a.join(".cargo-ok").is_file())
}

/// The fallback without cargo: cargo's default home's registry and git checkouts.
fn registry_path(name: &str) -> bool {
    name.contains("/.cargo/registry/") || name.contains("/.cargo/git/")
}

/// A crate's summaries file name, without its extension.
fn summary_name(tcx: TyCtxt<'_>, krate: rustc_hir::def_id::CrateNum) -> String {
    format!("{}-{:?}", tcx.crate_name(krate), tcx.stable_crate_id(krate))
}

/// Glue that is neither I/O nor an API call: conversions, builders, iterators, formatting.
fn is_plumbing(name: &str) -> bool {
    matches!(
        name,
        "new"
            | "from"
            | "into"
            | "default"
            | "clone"
            | "build"
            | "with"
            | "map"
            | "and_then"
            | "unwrap"
            | "expect"
            | "as_ref"
            | "as_mut"
            | "deref"
            | "deref_mut"
            | "drop"
            | "fmt"
            | "eq"
            | "ne"
            | "cmp"
            | "partial_cmp"
            | "hash"
            | "poll"
            | "into_future"
            | "call"
            | "call_mut"
            | "call_once"
            | "branch"
            | "from_residual"
            | "next"
            | "into_iter"
    ) || name.starts_with("with_")
        || name.starts_with("to_")
        || name.starts_with("as_")
        || name.starts_with("into_")
        || name.starts_with("from_")
}

/// Methods of the I/O traits (`AsyncWrite`/`AsyncWriteExt`, `io::Write`, `AsyncRead`, `io::Read`)
/// on a writer or reader that is not an in-memory buffer: a write or read of that object, named
/// by its type. Files are classified by [`io_effect`].
fn io_trait_effect(path: &str, name: &str, self_ty: Option<&str>) -> Option<(Domain, Access)> {
    let ty = self_ty?;
    let in_memory = [
        "Vec<",
        "Cursor<",
        "String",
        "Sink",
        "Empty",
        "&mut [u8]",
        "[u8]",
        "Repeat",
    ]
    .iter()
    .any(|m| ty.contains(m));
    if in_memory || ty.contains("fs::File") {
        return None;
    }
    let writes = (path.contains("AsyncWrite") || path.contains("io::Write"))
        && [
            "write",
            "flush",
            "shutdown",
            "poll_write",
            "poll_flush",
            "poll_shutdown",
        ]
        .iter()
        .any(|p| name.starts_with(p));
    let reads =
        (path.contains("AsyncRead") || path.contains("io::Read") || path.contains("BufRead"))
            && (name.starts_with("read")
                || name.starts_with("poll_read")
                || name.starts_with("fill_buf"));
    let domain = || Domain::Service(format!("io {ty}"));
    match (writes, reads) {
        (true, _) => Some((domain(), Access::Write)),
        (false, true) => Some((domain(), Access::Read)),
        _ => None,
    }
}

/// File operations on two paths, which write the second: the access to the first.
fn two_path_fs(name: &str) -> Option<Access> {
    match name {
        "copy" => Some(Access::Read),
        "rename" | "hard_link" | "symlink" | "soft_link" | "symlink_file" | "symlink_dir" => {
            Some(Access::Write)
        }
        _ => None,
    }
}

/// File, socket, process, environment and output operations of std and the async runtimes,
/// recognized by path: `(domain, access, whether the first argument is the target)`.
fn io_effect(path: &str, name: &str) -> Option<(Domain, Access, bool)> {
    // File operations: free functions of an `fs` module, and methods of open files, directory
    // builders and directory listings. `Metadata`, `Permissions` and `FileType` are plain values.
    let segments: Vec<&str> = path.split("::").collect();
    let free_fs_fn = segments.len() >= 2 && segments[segments.len() - 2] == "fs";
    let handle = ["File", "OpenOptions", "DirBuilder", "ReadDir", "DirEntry"]
        .iter()
        .any(|t| path.contains(&format!("fs::{t}")));
    if free_fs_fn || handle {
        if matches!(
            name,
            "new"
                | "options"
                | "file_name"
                | "path"
                | "file_type"
                | "try_clone"
                | "lock"
                | "unlock"
                | "try_lock"
        ) {
            return None;
        }
        // Moving the cursor changes no file content.
        if name.starts_with("seek") || matches!(name, "rewind" | "stream_position") {
            return Some((Domain::Fs, Access::Read, false));
        }
        let reads = psync_graph::fs_reads(name)
            || name.starts_with("read")
            || name.starts_with("metadata")
            || name == "exists"
            || name == "try_exists"
            || name == "next"
            || name == "next_entry";
        let access = if path.contains("OpenOptions") && name == "open" {
            // Unknown flags: may create or truncate.
            Access::Write
        } else if reads {
            Access::Read
        } else {
            Access::Write
        };
        // Free functions and constructors name the file in their first argument; methods of an
        // open file act on that file, whatever their argument.
        let named = free_fs_fn || matches!(name, "open" | "create" | "create_new");
        return Some((Domain::Fs, access, named));
    }
    // `Path`'s own queries of the file system (`p.exists()`, `p.metadata()`): reads of the file
    // the path names, which is the receiver.
    if (path.contains("path::Path") || path.contains("path::PathBuf"))
        && matches!(
            name,
            "exists"
                | "try_exists"
                | "is_file"
                | "is_dir"
                | "is_symlink"
                | "metadata"
                | "symlink_metadata"
                | "canonicalize"
                | "read_dir"
                | "read_link"
        )
    {
        return Some((Domain::Fs, Access::Read, true));
    }
    if path.contains("::net::") {
        let writes = name.starts_with("send") || name.starts_with("write") || name == "shutdown";
        let reads = name.starts_with("recv")
            || name.starts_with("read")
            || name.starts_with("peek")
            || name.starts_with("connect")
            || name.starts_with("accept")
            || name == "bind";
        return match (writes, reads) {
            (true, _) => Some((Domain::Net, Access::Write, false)),
            (false, true) => Some((Domain::Net, Access::Read, false)),
            _ => None,
        };
    }
    if path.contains("process::Command") || path.contains("process::Child") {
        return matches!(name, "output" | "status" | "spawn" | "kill" | "wait").then_some((
            Domain::Process,
            Access::Write,
            false,
        ));
    }
    if path.contains("process::exit") || path.contains("process::abort") {
        return Some((Domain::Process, Access::Write, false));
    }
    if path.contains("::env::") {
        return match name {
            "set_var" | "remove_var" | "set_current_dir" => {
                Some((Domain::Env, Access::Write, true))
            }
            "var" | "var_os" | "vars" | "vars_os" | "current_dir" => {
                Some((Domain::Env, Access::Read, true))
            }
            _ => None,
        };
    }
    if path.ends_with("io::_print") || path.ends_with("io::_eprint") {
        return Some((Domain::Output, Access::Ordered, false));
    }
    None
}

/// One chain of a concurrent level, as the macro tagged it.
struct Chain {
    body: DefId,
    /// The synchronous tail the macro split off the chain (`tailed`), run on a thread after
    /// `body`: its effects are the chain's too.
    tail: Option<DefId>,
    /// Its first and last statements, in program order within the region.
    order: u64,
    last: u64,
    exits: bool,
    /// Its first statement that may exit early (when `exits`).
    exit_at: u64,
    spec: bool,
    indep: bool,
    /// A job of synchronous code (`job_at`), not a future: it cannot be dropped halfway.
    sync: bool,
    span: Span,
    /// The chains (by first statement) it waits for at run time when their file paths overlap
    /// (`gated_by::<ON, PAIRS>()` in its body, with `PAIRS > 0`).
    gated_by: Vec<u64>,
}

/// A prefetched loop prefix, as the macro tagged it.
struct Prefix {
    body: DefId,
    terminates: bool,
    spec: bool,
}

pub struct Checker<'a, 'tcx> {
    pub analyzer: &'a mut Analyzer<'tcx>,
    pub findings: CrateFindings,
    notes: bool,
    deny: bool,
    /// `consistency = "strict"` in the crate's `psync.toml`.
    strict: bool,
    /// `files = "distinct"` (refused under `strict`): differently spelled paths name different
    /// files. Without it they may name one file, and a pair with a write conflicts.
    files_distinct: bool,
}

/// A top-level `key = "value"` of the crate's `psync.toml`.
fn psync_toml(key: &str) -> Option<String> {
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
    fn check_shared(&mut self, owner: LocalDefId) {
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
    fn markers(&self, def_id: DefId) -> (Vec<(u64, Vec<Chain>)>, Vec<Prefix>) {
        markers(self.analyzer.tcx, def_id)
    }
}

/// What the macro made concurrent in one body, read back from its markers: each join's chains
/// (`maybe_done_at`, `job_at`), by level, and each prefetched loop prefix (`over_at`).
fn markers(tcx: TyCtxt<'_>, def_id: DefId) -> (Vec<(u64, Vec<Chain>)>, Vec<Prefix>) {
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
    fn check_level(&mut self, function: DefId, chains: &[Chain]) {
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
    fn capture_var(&self, chain: &Chain, k: usize) -> Option<rustc_hir::HirId> {
        let local = chain.body.as_local()?;
        let captures = self.analyzer.tcx.closure_captures(local);
        captures.get(k).map(|c| c.get_root_variable())
    }

    /// `observe(x)` on the annotated function: the state behind `x` is measured on purpose.
    fn observed_var(&self, function: DefId, var: rustc_hir::HirId) -> bool {
        let tcx = self.analyzer.tcx;
        let name = tcx.hir_name(var).to_string();
        self.analyzer.statics.observed.contains(&(function, name))
    }

    /// The state behind chain capture `arg` is measured on purpose.
    fn observed_effect(&self, function: DefId, chain: &Chain, e: &Effect) -> bool {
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
    fn real_write(&self, function: DefId, chain: &Chain, e: &Effect) -> bool {
        e.writes() && e.domain != Domain::Output && !self.observed_effect(function, chain, e)
    }

    /// Whether effects of two chains of one level conflict. The state behind two captures is the
    /// same only if they hold the same variable of the annotated function.
    fn chains_conflict(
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

    fn check_prefix(&mut self, function: DefId, prefix: &Prefix) {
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
    fn shared_capture(&self, function: DefId, prefix: &Prefix, k: usize) -> bool {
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
    fn check_prefix_items(&mut self, function: DefId, prefix: &Prefix, summary: &Summary) {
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
    fn check_interior(&mut self, function: DefId, chains: &[Chain]) {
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

    fn report(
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
fn psync_generated(tcx: TyCtxt<'_>, span: Span) -> bool {
    span.from_expansion()
        && span
            .ctxt()
            .outer_expn_data()
            .macro_def_id
            .is_some_and(|d| tcx.crate_name(d.krate).as_str() == "psync_macros")
}

fn is_state(e: &Effect) -> bool {
    matches!(e.domain, Domain::State(_))
}

/// The body of an `async` block or async closure passed to a marker.
/// The `ON` of every `psync::__private::gated_by::<ON, PAIRS>()` call in a chain's body that
/// compares at least one pair (`PAIRS > 0`): a marker on a condition that compares nothing
/// gates nothing, and is ignored.
fn gated_by_of(tcx: TyCtxt<'_>, body: DefId) -> Vec<u64> {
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
fn keyed(effect: &Effect) -> bool {
    direct_fs(effect) || effect.domain == Domain::Fs && effect.passed
}

/// A file effect made by a call into a `fs` module from the chain itself (`fs::write(dst, ..)`,
/// `tokio::fs::read(src)`): what the macro saw in the tokens and compares at run time for a gate.
/// An effect reached through another function (a helper writing some other file) is not.
fn direct_fs(effect: &Effect) -> bool {
    effect.domain == Domain::Fs
        && effect
            .via
            .first()
            .is_some_and(|f| f.rsplit("::").nth(1) == Some("fs"))
}

fn coroutine_of(ty: Ty<'_>) -> Option<DefId> {
    match ty.kind() {
        ty::Coroutine(def_id, _) | ty::CoroutineClosure(def_id, _) | ty::Closure(def_id, _) => {
            Some(*def_id)
        }
        _ => None,
    }
}

/// `Some("RefCell")` when `ty`, behind references and shared pointers, is a cell, lock or atomic.
fn interior_kind<'tcx>(tcx: TyCtxt<'tcx>, mut ty: Ty<'tcx>) -> Option<String> {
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
fn awaiting_macro(mut span: Span) -> Option<(String, Span)> {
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
