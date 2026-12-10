//! What a loop body is: what its prefix may touch (`LoopScope`), its certificate, how it ends
//! (exits, breaks, guards).

use super::*;

/// What a loop's prefix may touch.
pub(super) struct LoopScope {
    /// Per-iteration names: the loop pattern and everything bound inside the body.
    pub(super) local: Set,
    /// Places the body writes that outlive an iteration.
    pub(super) carried: Set,
    /// `#[psync::independent]`: the programmer asserts iterations do not depend on each other.
    pub(super) independent: bool,
    /// The body may end the whole loop (`?`, `return`, `break`): later iterations that run ahead
    /// may be ones sequential code never reaches.
    pub(super) terminates: bool,
    /// `#[psync::speculate]` on the loop (or `speculate` on the function): writes may run ahead
    /// anyway.
    pub(super) speculate: bool,
    /// Writes in the body whose target is the same in every iteration (not computed from the
    /// item): they order every effect on the same resource across iterations.
    pub(super) carried_effects: Vec<Effect>,
}

impl LoopScope {
    pub(super) fn new(
        rw: &Rewriter,
        pattern: &[(Ident, bool)],
        body: &Block,
        attrs: &[syn::Attribute],
    ) -> Self {
        let mut local: Set = pattern.iter().map(|(i, _)| i.to_string()).collect();
        local.extend(bindings_in(body));
        let mut acc = Access::default();
        scan(
            body.to_token_stream(),
            &rw.scope.mutable,
            &rw.scope.handles,
            &mut acc,
        );
        let carried = acc
            .wpaths
            .into_iter()
            .filter(|p| !is_local(&local, p))
            .collect();
        let independent = attrs.iter().any(|a| is_psync_attr(a, "independent"));
        let speculate =
            rw.scope.effects.speculate || attrs.iter().any(|a| is_psync_attr(a, "speculate"));
        let carried_effects = body_effects(&body.stmts, &rw.scope.effects)
            .into_iter()
            .filter(|e| e.writes() && !e.target.mentions_any(&local))
            .collect();
        Self {
            local,
            carried,
            independent,
            // A panic ends the loop too (facts from the compiler).
            terminates: terminates(body)
                || body
                    .stmts
                    .iter()
                    .any(|s| effects::of_stmt(s, &rw.scope.effects).panics),
            speculate,
            carried_effects,
        }
    }

    /// The scope of straight-line code: there are no earlier iterations to run ahead of, so only
    /// the order within the block (which the scheduler and `take_prefix` keep) matters.
    pub(super) fn straight() -> Self {
        Self {
            local: Set::new(),
            carried: Set::new(),
            independent: true,
            terminates: false,
            speculate: true,
            carried_effects: Vec::new(),
        }
    }

    /// Why `n` cannot run ahead of earlier iterations, if it cannot.
    pub(super) fn refuses(&self, n: &Node) -> Option<String> {
        // Later items' writes would run before an earlier item ends the loop.
        if self.terminates
            && !self.speculate
            && !n.speculate
            && let Some(w) = n.effects.iter().find(|e| e.real_write())
        {
            return Some(format!(
                "would {} for later items before knowing whether an earlier item ends the loop \
                 (`#[psync::speculate]` allows it)",
                w.describe()
            ));
        }
        if self.independent {
            return None;
        }
        // A write whose target does not depend on the item hits the same resource every time.
        // State measured on purpose (`observed`) may, as in a region: its order is not kept, and
        // the loop's certificate lists it as hidden.
        if let Some(w) = n
            .effects
            .iter()
            .find(|e| e.writes() && !e.observed() && !e.target.mentions_any(&self.local))
        {
            return Some(format!("would {} in every iteration at once", w.describe()));
        }
        if let Some(why) = crate::effects::conflicts(&n.effects, &self.carried_effects) {
            return Some(format!("{why}, which every iteration performs"));
        }
        if let Some(w) = n.acc.wpaths.iter().find(|p| !is_local(&self.local, p)) {
            return Some(format!("writes `{w}`, which outlives the iteration"));
        }
        conflict(&self.carried, &n.acc.rpaths)
            .map(|c| format!("reads `{c}`, which the loop body writes"))
    }
}

/// The effects of a run of statements.
pub(super) fn body_effects(stmts: &[Stmt], config: &effects::Config) -> Vec<Effect> {
    stmts
        .iter()
        .flat_map(|s| effects::of_stmt(s, config).effects)
        .collect()
}

/// The loop's certificate (P3): one item's prefix and rest as places, per-item places marked
/// with the segment `$item`.
/// - `n/<x>` and `p/<x>..` for `x` bound in the loop (its pattern, its body's bindings) belong to
///   the item: `n/<x>/$item`.
/// - An effect whose target mentions such a name touches the item's own object: `$item` is
///   appended to its place (P3a, unless the generated code compares the targets).
/// - The prefix's exit slots are one per item, `x/$item`, which the rest reads (it replays them).
pub(super) fn loop_cert(
    prefix: &[Node],
    rest: &[Stmt],
    scope: &LoopScope,
    rw_scope: &crate::classify::Scope,
    pattern: &[(Ident, bool)],
) -> crate::LoopCertNodes {
    let mut local = scope.local.clone();
    local.extend(pattern.iter().map(|(i, _)| i.to_string()));
    let effects: Vec<&Effect> = prefix.iter().flat_map(|n| &n.effects).collect();
    let item = itemizer(&local, &effects);
    let mut pre = union_places(&ordered_nodes(prefix), true, &item);
    // A slot read inside the prefix is its own: the prefix's slot is written, not read.
    pre.reads
        .retain(|p| p.first().map(String::as_str) != Some("x"));
    let exits = prefix.iter().any(|n| n.exits || n.panics);
    let mut rest_cert = block_cert(rest, &local, rw_scope);
    if exits {
        // The rest runs after its item's recorded exits are replayed.
        rest_cert.reads.push(vec!["x".into(), "$item".into()]);
    }
    let mut own: Vec<Vec<String>> = prefix
        .iter()
        .flat_map(|n| &n.defs)
        .map(|(d, _)| vec!["n".to_string(), d.to_string(), "$item".to_string()])
        .collect();
    if exits {
        own.push(vec!["x".into(), "$item".into()]);
    }
    let mut cert = crate::LoopCertNodes {
        pre,
        rest: rest_cert,
        exits,
        speculate: scope.speculate,
        independent: scope.independent,
        own,
        ..Default::default()
    };
    cert.item_targets = item_targets(&cert);
    cert
}

/// The nodes' places, as a region's certificate has them, but without the ordering place `e`
/// where the compiler's facts make it redundant: with facts active and no guessed call (a loop is
/// certified only then), every call's effect is among the node's places. A macro's body is not
/// read for effects, so a statement that invokes one (other than a few that only build values)
/// keeps `e`, and so does every node without facts.
pub(super) fn ordered_nodes(nodes: &[Node]) -> Vec<crate::CertNode> {
    let facts = crate::facts::active();
    crate::schedule::cert_nodes(nodes)
        .into_iter()
        .zip(nodes)
        .map(|(mut c, n)| {
            if facts && !invokes_macro(&n.stmt) {
                c.writes
                    .retain(|p| p.first().map(String::as_str) != Some("e"));
            }
            c
        })
        .collect()
}

/// The statement invokes a macro other than ones that only build a value.
pub(super) fn invokes_macro(stmt: &Stmt) -> bool {
    struct V(bool);
    impl<'ast> syn::visit::Visit<'ast> for V {
        fn visit_macro(&mut self, m: &'ast syn::Macro) {
            let name = crate::classify::macro_name(m);
            if !matches!(
                name.as_str(),
                "format" | "vec" | "matches" | "concat" | "stringify" | "line" | "file" | "column"
            ) {
                self.0 = true;
            }
        }
        fn visit_item(&mut self, _: &'ast syn::Item) {}
    }
    let mut v = V(false);
    syn::visit::Visit::visit_stmt(&mut v, stmt);
    v.0
}

/// Some effect's place is marked as the item's own.
pub(super) fn item_targets(c: &crate::LoopCertNodes) -> bool {
    [&c.pre, &c.rest, &c.carried]
        .iter()
        .flat_map(|n| n.reads.iter().chain(&n.writes))
        .any(|p| {
            p.first().map(String::as_str) == Some("w")
                && p.last().map(String::as_str) == Some("$item")
        })
}

/// How a place of one item's block is written in a loop certificate: names bound in the loop, and
/// the places of effects whose target mentions one (unless another effect has that place too),
/// get the segment `$item`; exit slots are the item's slot `x/$item`.
pub(super) fn itemizer<'a>(
    local: &'a Set,
    effects: &[&Effect],
) -> impl Fn(&Vec<String>) -> Vec<String> + 'a {
    let mut item_places: Vec<Vec<String>> = Vec::new();
    let mut shared_places: Vec<Vec<String>> = Vec::new();
    for e in effects {
        if e.target.mentions_any(local) {
            item_places.push(e.place());
        } else {
            shared_places.push(e.place());
        }
    }
    item_places.retain(|p| !shared_places.contains(p));
    move |p: &Vec<String>| -> Vec<String> {
        let mut p = p.clone();
        if p.first().map(String::as_str) == Some("x") {
            return vec!["x".into(), "$item".into()];
        }
        let own_name = matches!(p.first().map(String::as_str), Some("n" | "p"))
            && p.get(1)
                .is_some_and(|x| local.contains(x) || x.starts_with("__psync"));
        if own_name {
            p.insert(2, "$item".into());
        } else if item_places.contains(&p) {
            p.push("$item".into());
        }
        p
    }
}

/// The union of nodes' places, each written per item; exit slots dropped unless `keep_slots`.
pub(super) fn union_places(
    nodes: &[crate::CertNode],
    keep_slots: bool,
    item: &impl Fn(&Vec<String>) -> Vec<String>,
) -> crate::CertNode {
    let mut out = crate::CertNode::default();
    let slot = |p: &&Vec<String>| keep_slots || p.first().map(String::as_str) != Some("x");
    let add = |into: &mut Vec<Vec<String>>, p: Vec<String>| {
        if !into.contains(&p) {
            into.push(p);
        }
    };
    for n in nodes {
        for p in n.reads.iter().filter(slot) {
            add(&mut out.reads, item(p));
        }
        for p in n.writes.iter().filter(slot) {
            add(&mut out.writes, item(p));
        }
        for p in &n.observed {
            add(&mut out.observed, item(p));
        }
    }
    out
}

/// One item's block of statements (a rest, or fission's carried part) as one node: each
/// statement classified as a region's node is, or, if it stays in place (a barrier, such as an
/// inner loop), by its accesses and effects, and as an ordered effect. Exit slots are dropped:
/// a block's own exits are taken in place.
pub(super) fn block_cert(
    stmts: &[Stmt],
    local: &Set,
    rw_scope: &crate::classify::Scope,
) -> crate::CertNode {
    let mut nodes: Vec<Node> = Vec::new();
    let mut barriers: Vec<crate::CertNode> = Vec::new();
    let mut effects: Vec<Effect> = Vec::new();
    for s in stmts {
        match classify(s, rw_scope, false) {
            Class::Node(n) => {
                effects.extend(n.effects.iter().cloned());
                nodes.push(*n);
            }
            Class::Barrier(_) => {
                let found = effects::of_stmt(s, &rw_scope.effects).effects;
                let mut acc = Access::default();
                scan(
                    s.to_token_stream(),
                    &rw_scope.mutable,
                    &rw_scope.handles,
                    &mut acc,
                );
                let path = |p: &String| -> Vec<String> {
                    std::iter::once("p".to_string())
                        .chain(p.split('.').map(str::to_string))
                        .collect()
                };
                let mut n = crate::CertNode::default();
                n.reads
                    .extend(acc.uses.iter().map(|u| vec!["n".to_string(), u.clone()]));
                n.reads.extend(acc.rpaths.iter().map(path));
                n.writes.extend(acc.wpaths.iter().map(path));
                let mut defs = Vec::new();
                if let Stmt::Local(l) = s {
                    pat_idents(&l.pat, &mut defs);
                }
                n.writes.extend(
                    defs.iter()
                        .map(|(d, _)| vec!["n".to_string(), d.to_string()]),
                );
                for e in &found {
                    if e.writes() {
                        n.writes.push(e.place());
                    } else {
                        n.reads.push(e.place());
                    }
                    n.reads.extend(e.extra_reads());
                }
                n.writes.push(vec!["e".to_string()]);
                effects.extend(found);
                barriers.push(n);
            }
        }
    }
    let refs: Vec<&Effect> = effects.iter().collect();
    let item = itemizer(local, &refs);
    let mut all = ordered_nodes(&nodes);
    all.extend(barriers);
    union_places(&all, false, &item)
}

/// True when `body` may end the loop it belongs to: a `?` or `return` anywhere outside closures
/// and async blocks, a `break` that leaves it, or a `continue` aimed at an outer loop.
pub(super) fn terminates(body: &Block) -> bool {
    struct V {
        depth: usize,
        labels: Vec<String>,
        found: bool,
    }
    impl V {
        fn leaves(&self, label: Option<&syn::Lifetime>) -> bool {
            match label {
                Some(l) => !self.labels.contains(&l.ident.to_string()),
                None => self.depth == 0,
            }
        }
        fn nested(&mut self, label: Option<&syn::Label>, f: impl FnOnce(&mut Self)) {
            if let Some(l) = label {
                self.labels.push(l.name.ident.to_string());
            }
            self.depth += 1;
            f(self);
            self.depth -= 1;
            if label.is_some() {
                self.labels.pop();
            }
        }
    }
    impl<'ast> syn::visit::Visit<'ast> for V {
        fn visit_expr_try(&mut self, e: &'ast syn::ExprTry) {
            self.found = true;
            syn::visit::visit_expr_try(self, e);
        }
        fn visit_expr_return(&mut self, _: &'ast syn::ExprReturn) {
            self.found = true;
        }
        fn visit_expr_break(&mut self, e: &'ast syn::ExprBreak) {
            self.found |= self.leaves(e.label.as_ref());
        }
        fn visit_expr_continue(&mut self, e: &'ast syn::ExprContinue) {
            // A plain `continue` only ends its own iteration.
            self.found |= e.label.is_some() && self.leaves(e.label.as_ref());
        }
        fn visit_expr_for_loop(&mut self, e: &'ast ExprForLoop) {
            self.visit_expr(&e.expr);
            self.nested(e.label.as_ref(), |v| v.visit_block(&e.body));
        }
        fn visit_expr_while(&mut self, e: &'ast syn::ExprWhile) {
            self.visit_expr(&e.cond);
            self.nested(e.label.as_ref(), |v| v.visit_block(&e.body));
        }
        fn visit_expr_loop(&mut self, e: &'ast syn::ExprLoop) {
            self.nested(e.label.as_ref(), |v| v.visit_block(&e.body));
        }
        fn visit_expr_closure(&mut self, _: &'ast syn::ExprClosure) {}
        fn visit_expr_async(&mut self, _: &'ast syn::ExprAsync) {}
        fn visit_item(&mut self, _: &'ast syn::Item) {}
        fn visit_macro(&mut self, m: &'ast syn::Macro) {
            // `bail!`, `ensure!` and `?` inside macros return early too.
            let name = crate::classify::macro_name(m);
            self.found |= matches!(
                name.as_str(),
                "bail" | "ensure" | "try" | "return_err" | "fail"
            );
        }
    }
    let mut v = V {
        depth: 0,
        labels: Vec::new(),
        found: false,
    };
    syn::visit::Visit::visit_block(&mut v, body);
    v.found
}

/// Whether a branch ends in a value (`if c { f().await } else { x }`), which cannot be moved into
/// a hoisted chain. Loops and `if`s without `else` at the end are statements of type `()`.
pub(super) fn yields_value(branch: &Block) -> bool {
    match branch.stmts.last() {
        Some(Stmt::Expr(Expr::ForLoop(_) | Expr::While(_), None)) => false,
        Some(Stmt::Expr(Expr::If(i), None)) => i.else_branch.is_some(),
        Some(Stmt::Expr(_, None)) => true,
        _ => false,
    }
}

pub(super) fn is_local(local: &Set, path: &str) -> bool {
    local.contains(root(path)) || root(path).starts_with("__psync")
}

/// `for a in xs { for b in f(a) { body } }` as `for (a, b) in <pairs> { body }`, when that is the
/// same loop: the outer body is only the inner loop, neither loop is labeled, `body` has no
/// `break` (which would end only the inner loop), and the outer item is a plain binding (it is
/// paired with every inner item, so it must be `Copy`, such as a reference; otherwise the
/// generated code does not compile rather than changing meaning).
pub(super) fn flatten(f: &ExprForLoop) -> Option<ExprForLoop> {
    let [Stmt::Expr(Expr::ForLoop(inner), _)] = &f.body.stmts[..] else {
        return None;
    };
    let syn::Pat::Ident(outer) = &*f.pat else {
        return None;
    };
    if f.label.is_some() || inner.label.is_some() || outer.by_ref.is_some() || breaks(&inner.body) {
        return None;
    }
    let (a, xs, b, ys, body) = (&outer.ident, &f.expr, &inner.pat, &inner.expr, &inner.body);
    let attrs = &f.attrs;
    let pairs: Expr = syn::parse_quote! {
        ::core::iter::IntoIterator::into_iter(#xs).flat_map(move |#a| {
            ::core::iter::IntoIterator::into_iter(#ys).map(move |__psync_inner| (#a, __psync_inner))
        })
    };
    // Bind the outer item only if the body uses it.
    let outer_pat = if mentions(body.to_token_stream()).contains(&a.to_string()) {
        quote!(#a)
    } else {
        quote!(_)
    };
    Some(syn::parse_quote!(#(#attrs)* for (#outer_pat, #b) in #pairs #body))
}

/// True when `body` contains a `break` that would leave it (not one inside a nested loop).
pub(super) fn breaks(body: &Block) -> bool {
    struct V(usize, bool);
    impl<'ast> syn::visit::Visit<'ast> for V {
        fn visit_expr_break(&mut self, _: &'ast syn::ExprBreak) {
            self.1 |= self.0 == 0;
        }
        fn visit_expr_for_loop(&mut self, e: &'ast ExprForLoop) {
            self.0 += 1;
            syn::visit::visit_expr_for_loop(self, e);
            self.0 -= 1;
        }
        fn visit_expr_while(&mut self, e: &'ast syn::ExprWhile) {
            self.0 += 1;
            syn::visit::visit_expr_while(self, e);
            self.0 -= 1;
        }
        fn visit_expr_loop(&mut self, e: &'ast syn::ExprLoop) {
            self.0 += 1;
            syn::visit::visit_expr_loop(self, e);
            self.0 -= 1;
        }
        fn visit_expr_closure(&mut self, _: &'ast syn::ExprClosure) {}
    }
    let mut v = V(0, false);
    syn::visit::Visit::visit_block(&mut v, body);
    v.1
}

/// The condition of `if c { ..; continue | break | return .. }` (no `else`) when `c` is pure.
pub(super) fn exit_guard(stmt: &Stmt) -> Option<&Expr> {
    let Stmt::Expr(Expr::If(i), _) = stmt else {
        return None;
    };
    let ends_in_exit = matches!(
        i.then_branch.stmts.last(),
        Some(Stmt::Expr(
            Expr::Continue(_) | Expr::Break(_) | Expr::Return(_),
            _
        ))
    );
    (i.else_branch.is_none()
        && ends_in_exit
        && !matches!(&*i.cond, Expr::Let(_))
        && crate::classify::is_pure(&i.cond))
    .then_some(&*i.cond)
}

pub(super) fn describe(f: &ExprForLoop) -> String {
    format!(
        "for {} in {}",
        f.pat.to_token_stream(),
        f.expr.to_token_stream()
    )
    .chars()
    .take(60)
    .collect()
}
