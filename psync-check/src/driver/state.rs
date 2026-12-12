//! Where values live in a body, and what hidden state a statement holds or reaches: `Held`,
//! `Statics` and `Origins`.

use super::*;

/// Where a value lives in a body: a local, or, in a closure or coroutine, one of its captured
/// values (upvar `k`) or a slot of a suspended coroutine's state (variant, field), where locals
/// live across an `await`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Root {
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
pub(crate) struct Held {
    pub(crate) srcs: HashMap<Root, Src>,
    /// The local function whose call produced the value (a future returned by an `async fn`),
    /// followed through moves, borrows, `into_future` and `Pin::new_unchecked`.
    pub(crate) origin: HashMap<Root, DefId>,
    /// Locals that hold the closure or coroutine itself (`_7 = copy (_1.0)` of `Pin<&mut _>`).
    pub(crate) selves: HashSet<mir::Local>,
    pub(crate) nested: bool,
    pub(crate) coroutine: bool,
}

impl Held {
    pub(crate) fn new<'tcx>(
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
    pub(crate) fn root(&self, p: &mir::Place<'_>) -> Option<Root> {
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
    pub(crate) fn split<'a, 'tcx>(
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
    pub(crate) fn target_root(&self, p: &mir::Place<'_>) -> Option<Root> {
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
    pub(crate) fn base(&self, p: &mir::Place<'_>) -> Root {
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
    pub(crate) fn origin_of(&self, op: &Operand<'_>) -> Option<DefId> {
        match op {
            Operand::Copy(p) | Operand::Move(p) => self.origin.get(&self.root(p)?).copied(),
            _ => None,
        }
    }

    /// What an operand of this body holds.
    pub(crate) fn of<'tcx>(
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
pub(crate) const STATE_READS: &[&str] = &[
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

pub(crate) fn last_segment(path: &str) -> String {
    let path = path.split('<').next().unwrap_or(path);
    path.rsplit("::").next().unwrap_or(path).to_string()
}

/// Types whose every instance holds state that a shared reference can change.
pub(crate) fn is_interior_name(n: &str) -> bool {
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
pub(crate) fn deep_freeze<'tcx>(
    tcx: TyCtxt<'tcx>,
    env: TypingEnv<'tcx>,
    ty: Ty<'tcx>,
    depth: usize,
) -> bool {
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
pub(crate) fn constants<'a, 'tcx>(body: &'a mir::Body<'tcx>) -> Vec<&'a mir::ConstOperand<'tcx>> {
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
    pub(crate) tcx: TyCtxt<'tcx>,
    /// `(parent, name)` of the items marked observed: the attribute leaves a sibling
    /// `const __PSYNC_OBSERVED_<NAME>: () = ();`.
    pub(crate) observed: Rc<HashSet<(DefId, String)>>,
}

impl<'tcx> Statics<'tcx> {
    pub(crate) fn new(tcx: TyCtxt<'tcx>) -> Self {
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
    pub(crate) fn path(&self, def: DefId) -> String {
        let tcx = self.tcx;
        let path = display_path(tcx, def);
        if def.is_local() {
            format!("{}::{path}", tcx.crate_name(LOCAL_CRATE))
        } else {
            path
        }
    }

    pub(crate) fn observed(&self, def: DefId) -> bool {
        def.is_local()
            && self.tcx.opt_item_name(def).is_some_and(|n| {
                self.observed
                    .contains(&(self.tcx.parent(def), n.as_str().to_string()))
            })
    }

    /// The `static` a constant points to, or the `thread_local!` key it is (directly or as a
    /// promoted `&KEY`). Statics of published crates are left out: their internal state (runtime
    /// contexts, caches) is assumed not to change what the program computes.
    pub(crate) fn static_of(&self, c: &mir::ConstOperand<'tcx>, depth: usize) -> Option<DefId> {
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
pub(crate) enum Def<'tcx> {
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
pub(crate) struct Origins<'tcx> {
    pub(crate) defs: HashMap<Root, Vec<Def<'tcx>>>,
    pub(crate) arg_count: usize,
    pub(crate) nested: bool,
    /// Each root's answer, once known (`None`: being computed, so a cycle: unknown).
    pub(crate) memo: std::cell::RefCell<HashMap<Root, Option<Ident>>>,
}

impl<'tcx> Origins<'tcx> {
    pub(crate) fn new(tcx: TyCtxt<'tcx>, held: &Held, body: &mir::Body<'tcx>) -> Self {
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
    pub(crate) fn operand(
        &self,
        st: &Statics<'tcx>,
        held: &Held,
        op: &Operand<'tcx>,
        depth: usize,
    ) -> Ident {
        match op {
            Operand::Copy(p) | Operand::Move(p) => self.load(st, held, p, depth),
            Operand::Constant(c) => self.constant(st, c),
            _ => Ident::Unknown,
        }
    }

    pub(crate) fn constant(&self, st: &Statics<'tcx>, c: &mir::ConstOperand<'tcx>) -> Ident {
        match st.static_of(c, 0) {
            Some(def) => Ident::Static(st.path(def), st.observed(def)),
            None => Ident::Unknown,
        }
    }

    /// The pointer stored at `p`: a whole root holds what it was assigned; a pointer read from
    /// behind another pointer is named by the object it was read from.
    pub(crate) fn load(
        &self,
        st: &Statics<'tcx>,
        held: &Held,
        p: &mir::Place<'tcx>,
        depth: usize,
    ) -> Ident {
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
    pub(crate) fn object(
        &self,
        st: &Statics<'tcx>,
        held: &Held,
        p: &mir::Place<'tcx>,
        depth: usize,
    ) -> Ident {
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
    pub(crate) fn value(&self, st: &Statics<'tcx>, held: &Held, root: Root, depth: usize) -> Ident {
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

    pub(crate) fn compute(
        &self,
        st: &Statics<'tcx>,
        held: &Held,
        root: Root,
        depth: usize,
    ) -> Ident {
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
