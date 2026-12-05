//! Running loop iterations ahead.
//!
//! **Prefetch.** When the awaited statements at the front of a `for` loop body (its *prefix*) only
//! touch per-iteration data, psync starts the prefixes of up to `bound` later iterations while the
//! rest of the body still runs in order:
//!
//! ```text
//! for x in xs { let y = fetch(x).await?; out.push(y); }
//! // becomes
//! let each = over(&xs, async |x| { <prefix, exits recorded> });
//! let items = join_all_bounded(xs.into_iter().map(|x| each(x)).collect::<Vec<_>>(), bound).await;
//! for (exits.., bindings) in items { <re-raise exits>; let (x, y) = bindings; out.push(y); }
//! ```
//!
//! **Guards.** `if c { .. }` around awaited work becomes a prefix binding
//! `let g = if c { Some(<work>) } else { None };`, and an early exit `if c { ..; continue; }`
//! followed by awaited work becomes `let g = if c { None } else { Some(<work>) };` (with `c`
//! pure), so the work runs ahead exactly for the items that reach it.
//!
//! **Fission.** When the body starts with statements that update loop-carried state without
//! awaiting (dedupe sets, map removals, permit reservations), those run first for every item in a
//! plain loop, and the remaining body is prefetched. Exits in that first loop that would end the
//! whole loop (`return`, `?`, `break` to an outer loop) are deferred until the items before them
//! have been processed, which is where sequential code performs them.

use crate::access::{Access, Set, conflict, mentions, root, scan};
use crate::classify::{
    Class, Exits, Node, bindings_in, classify, is_psync_attr, line_of, pat_has_ref, pat_idents,
};
use crate::effects::{self, Effect};
use crate::exits::ExitRewriter;
use crate::rewrite::Rewriter;
use crate::schedule::chain_code;
use crate::{LoopReport, hoist};
use proc_macro2::{Ident, TokenStream};
use quote::{ToTokens, format_ident, quote};
use syn::{Block, Expr, ExprForLoop, Stmt, spanned::Spanned, visit_mut::VisitMut};

/// What a loop's prefix may touch.
struct LoopScope {
    /// Per-iteration names: the loop pattern and everything bound inside the body.
    local: Set,
    /// Places the body writes that outlive an iteration.
    carried: Set,
    /// `#[psync::independent]`: the programmer asserts iterations do not depend on each other.
    independent: bool,
    /// The body may end the whole loop (`?`, `return`, `break`): later iterations that run ahead
    /// may be ones sequential code never reaches.
    terminates: bool,
    /// `#[psync::speculate]` on the loop (or `speculate` on the function): writes may run ahead
    /// anyway.
    speculate: bool,
    /// Writes in the body whose target is the same in every iteration (not computed from the
    /// item): they order every effect on the same resource across iterations.
    carried_effects: Vec<Effect>,
}

impl LoopScope {
    fn new(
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
    fn straight() -> Self {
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
    fn refuses(&self, n: &Node) -> Option<String> {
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
fn body_effects(stmts: &[Stmt], config: &effects::Config) -> Vec<Effect> {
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
fn loop_cert(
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
fn ordered_nodes(nodes: &[Node]) -> Vec<crate::CertNode> {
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
fn invokes_macro(stmt: &Stmt) -> bool {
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
fn item_targets(c: &crate::LoopCertNodes) -> bool {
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
fn itemizer<'a>(local: &'a Set, effects: &[&Effect]) -> impl Fn(&Vec<String>) -> Vec<String> + 'a {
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
fn union_places(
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
fn block_cert(stmts: &[Stmt], local: &Set, rw_scope: &crate::classify::Scope) -> crate::CertNode {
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
fn terminates(body: &Block) -> bool {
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
fn yields_value(branch: &Block) -> bool {
    match branch.stmts.last() {
        Some(Stmt::Expr(Expr::ForLoop(_) | Expr::While(_), None)) => false,
        Some(Stmt::Expr(Expr::If(i), None)) => i.else_branch.is_some(),
        Some(Stmt::Expr(_, None)) => true,
        _ => false,
    }
}

fn is_local(local: &Set, path: &str) -> bool {
    local.contains(root(path)) || root(path).starts_with("__psync")
}

/// `for a in xs { for b in f(a) { body } }` as `for (a, b) in <pairs> { body }`, when that is the
/// same loop: the outer body is only the inner loop, neither loop is labeled, `body` has no
/// `break` (which would end only the inner loop), and the outer item is a plain binding (it is
/// paired with every inner item, so it must be `Copy`, such as a reference; otherwise the
/// generated code does not compile rather than changing meaning).
fn flatten(f: &ExprForLoop) -> Option<ExprForLoop> {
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
fn breaks(body: &Block) -> bool {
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
fn exit_guard(stmt: &Stmt) -> Option<&Expr> {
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

fn describe(f: &ExprForLoop) -> String {
    format!(
        "for {} in {}",
        f.pat.to_token_stream(),
        f.expr.to_token_stream()
    )
    .chars()
    .take(60)
    .collect()
}

impl Rewriter<'_> {
    /// Rewrite a `for` loop by prefetching or by fission then prefetching; `None` (recorded in
    /// the report) leaves it as written.
    pub(crate) fn rewrite_loop(&mut self, f: &ExprForLoop) -> Option<Expr> {
        let (label, line, end_line) = (
            describe(f),
            line_of(f.for_token.span()),
            crate::classify::end_line_of(f.span()),
        );
        // `#[psync::seq]` keeps the loop as written (its body is still rewritten inside).
        if f.attrs.iter().any(|a| is_psync_attr(a, "seq")) {
            self.report.loops.push(LoopReport {
                label,
                line,
                end_line,
                reason: "marked #[psync::seq]".into(),
                ..Default::default()
            });
            return None;
        }
        // A loop whose body is only another loop is treated as one loop over the pairs, so the
        // awaited work of later outer items can run ahead too.
        let flat = flatten(f);
        let f = flat.as_ref().unwrap_or(f);
        let outcome = self.prefetch(f).or_else(|why| self.fission(f).ok_or(why));
        match outcome {
            Ok((expr, prefetched)) => {
                let bound = self.options.bound;
                self.report.loops.push(LoopReport {
                    label,
                    line,
                    end_line,
                    prefetched,
                    bound,
                    changed: true,
                    reason: String::new(),
                    check: std::mem::take(&mut self.loop_check),
                    stream: std::mem::take(&mut self.loop_stream),
                    prefetched_lines: std::mem::take(&mut self.loop_lines),
                    prefetched_cols: std::mem::take(&mut self.loop_cols),
                    flattened: flat.is_some(),
                    relies: std::mem::take(&mut self.loop_relies),
                    plan: std::mem::take(&mut self.loop_plan),
                    guessed: std::mem::take(&mut self.loop_guessed),
                    cert: self.loop_cert.take(),
                });
                Some(expr)
            }
            Err(reason) => {
                self.report.loops.push(LoopReport {
                    label,
                    line,
                    end_line,
                    reason,
                    ..Default::default()
                });
                None
            }
        }
    }

    /// Rewrite a `while`/`while let` loop by fission. Only with `#[psync::independent]`: the
    /// condition must be driven by the statements before the first await, which tokens cannot show.
    pub(crate) fn rewrite_while(&mut self, w: &syn::ExprWhile) -> Option<Expr> {
        if !w.attrs.iter().any(|a| is_psync_attr(a, "independent")) {
            return None;
        }
        let cond = &w.cond;
        let head = quote!(while #cond);
        let label = format!("while {}", cond.to_token_stream())
            .chars()
            .take(60)
            .collect();
        let (line, end_line) = (
            line_of(w.while_token.span()),
            crate::classify::end_line_of(w.span()),
        );
        match self.fission_with(head, &w.label, &w.attrs, &[], &w.body) {
            Some((expr, prefetched)) => {
                let bound = self.options.bound;
                self.report.loops.push(LoopReport {
                    label,
                    line,
                    end_line,
                    prefetched,
                    bound,
                    changed: true,
                    reason: String::new(),
                    check: std::mem::take(&mut self.loop_check),
                    stream: std::mem::take(&mut self.loop_stream),
                    prefetched_lines: std::mem::take(&mut self.loop_lines),
                    prefetched_cols: std::mem::take(&mut self.loop_cols),
                    flattened: false,
                    relies: std::mem::take(&mut self.loop_relies),
                    plan: std::mem::take(&mut self.loop_plan),
                    guessed: std::mem::take(&mut self.loop_guessed),
                    cert: self.loop_cert.take(),
                });
                Some(expr)
            }
            None => {
                let reason = "no awaited work can run ahead after the statements before it".into();
                self.report.loops.push(LoopReport {
                    label,
                    line,
                    end_line,
                    reason,
                    ..Default::default()
                });
                None
            }
        }
    }

    /// Prefetch the loop's awaited prefix. Returns the replacement and the prefetched labels.
    fn prefetch(&mut self, f: &ExprForLoop) -> Result<(Expr, Vec<String>), String> {
        if pat_has_ref(&f.pat) {
            return Err("`ref` in the loop pattern".into());
        }
        let mut pattern = Vec::new();
        pat_idents(&f.pat, &mut pattern);
        let scope = LoopScope::new(self, &pattern, &f.body, &f.attrs);
        self.refusal = None;
        let (prefix, rest) = self.take_prefix(f.body.stmts.clone(), true, &scope);
        if prefix.is_empty() {
            return Err(self
                .refusal
                .take()
                .unwrap_or_else(|| "no awaited statement can run ahead".into()));
        }
        // `#[psync::par]` with `#[psync::stream]`: the ready rests run together on threads, so
        // two items' rests must not meet either (`rr`).
        let par_asked = f.attrs.iter().any(|a| is_psync_attr(a, "par"))
            && f.attrs.iter().any(|a| is_psync_attr(a, "stream"));
        let check = target_check(
            &crate::gates::Compare {
                krate: &self.options.krate,
                owned_files: self.options.owned_files,
            },
            f,
            &pattern,
            &prefix,
            &rest,
            &scope,
            &self.scope.effects,
            par_asked,
        );
        let loop_check = match &check {
            Ok(Some(_)) => "checked at run time".into(),
            Ok(None) => String::new(),
            Err(why) => format!("assumed distinct: {why}"),
        };
        // The prefix runs as one chain per item; its bindings flow into the rest of the body.
        let krate = self.options.krate.clone();
        let rest_mentions: Set = rest
            .iter()
            .flat_map(|s| mentions(s.to_token_stream()))
            .collect();
        let members: Vec<&Node> = prefix.iter().collect();
        let k = self.next();
        // P5 for loops: each prefix statement is named (`prefix_at::<k, i>`), the rest's start is
        // named (`rest_at::<k, REST>`), and the plan is embedded as `__PSYNC_LOOP_<k>`.
        let loop_k = proc_macro2::Literal::usize_unsuffixed(k);
        // The loop's site: its plan, file and function, which the `trace` feature records runs by.
        let site = format_ident!("__PSYNC_LOOP_SITE_{}", k);
        let marks: Vec<TokenStream> = (0..members.len())
            .map(|i| {
                let i = proc_macro2::Literal::usize_unsuffixed(i);
                quote!(#krate::__private::prefix_at::<#loop_k, #i>(&#site);)
            })
            .collect();
        let code = crate::schedule::chain_code_with(
            &krate,
            &self.scope.fresh,
            &members,
            &rest_mentions,
            k,
            &pattern,
            None,
            Some(&marks),
        );
        let rest_count = proc_macro2::Literal::usize_unsuffixed(rest.len());
        // The prefix statements that can exit, each replayed before the item's rest.
        let exits: Vec<String> = code
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.idents().is_empty())
            .map(|(i, _)| i.to_string())
            .collect();
        // `#[psync::stream]`: each rest runs as soon as its prefix has finished. Only when a
        // prefix writes nothing (cancelling one that is still running, when a rest ends the
        // loop, undoes nothing sequential code did) and the rest does not await (while it runs,
        // the remaining prefixes are not polled).
        let stream_asked = f.attrs.iter().any(|a| is_psync_attr(a, "stream"));
        let stream_refused = if !stream_asked {
            None
        } else if let Some(w) = prefix
            .iter()
            .flat_map(|n| n.effects.iter())
            .find(|e| e.real_write())
        {
            Some(format!("its prefix would {}", w.describe()))
        } else if rest.iter().any(|s| has_await(s.to_token_stream())) {
            Some("its rest awaits".to_string())
        } else {
            None
        };
        let streamed = stream_asked && stream_refused.is_none();
        // Rests on threads: only a streamed loop whose prefix cannot exit, whose rest jumps
        // nowhere (it runs in a closure), and whose rests share nothing they write: no place
        // that outlives an item, no write with the same target for every item.
        let par_refused = if !par_asked {
            None
        } else if !streamed {
            Some("its rests are not streamed".to_string())
        } else if !exits.is_empty() {
            Some("its prefix may exit".to_string())
        } else if rest.iter().any(|s| has_jump(s.to_token_stream())) {
            Some("its rest may end the loop (`?`, `return`, `break` or `continue`)".to_string())
        } else if let Some(c) = scope.carried.iter().next() {
            Some(format!("its rest writes `{c}`, which outlives an item"))
        } else {
            scope
                .carried_effects
                .first()
                .map(|e| format!("its rest would {} for every item", e.describe()))
        };
        let par = par_asked && par_refused.is_none();
        let plan = format!(
            "loop prefix {} rest {} exits {}{}",
            members.len(),
            rest.len(),
            if exits.is_empty() {
                "none".to_string()
            } else {
                exits.join(",")
            },
            if par {
                " streamed par"
            } else if streamed {
                " streamed"
            } else {
                ""
            }
        );
        // A loop is certified only if no guess decided an effect, in its prefix or its rest.
        let loop_guessed: Vec<(usize, String)> = prefix
            .iter()
            .flat_map(|n| n.guessed.iter().map(move |g| (n.line, g.clone())))
            .chain(rest.iter().flat_map(|s| {
                let line = line_of(s.span());
                effects::of_stmt(s, &self.scope.effects)
                    .guessed
                    .into_iter()
                    .map(move |g| (line, g))
            }))
            .collect();
        let plan_name = format_ident!("__PSYNC_LOOP_{}", k);
        let mut rest_block = Block {
            brace_token: f.body.brace_token,
            stmts: rest,
        };
        let loop_cert = loop_cert(&prefix, &rest_block.stmts, &scope, &self.scope, &pattern);
        // Loops inside the rest report first: this loop's own report is set after them.
        self.visit_block_mut(&mut rest_block);
        self.loop_check = loop_check;
        self.loop_stream = match (&stream_refused, streamed, &par_refused) {
            (_, true, _) if par => "rests streamed, on threads".to_string(),
            (_, true, Some(why)) => format!("rests streamed, not on threads: {why}"),
            (_, true, None) => "rests streamed".to_string(),
            (Some(why), _, _) => format!("rests not streamed: {why}"),
            (None, false, _) => String::new(),
        };
        self.loop_plan = plan.clone();
        self.loop_guessed = loop_guessed;
        self.loop_cert = Some(loop_cert);

        let (pat, iter, bound) = (&f.pat, &f.expr, self.options.bound);
        let attrs = f.attrs.iter().filter(|a| {
            !is_psync_attr(a, "independent")
                && !is_psync_attr(a, "stream")
                && !is_psync_attr(a, "par")
        });
        let loop_label = &f.label;
        let (chain, slot_idents, bindings) =
            (&code.body, code.slot_idents(), code.binding_pattern());
        // Each slot's replay names itself (`exit_at::<k, slot>`), so the driver can check it runs
        // before the item's rest (P5).
        let reraise = code
            .slots
            .iter()
            .enumerate()
            .map(|(i, s)| s.reraise(&krate, Some((k, i))));
        let rest_stmts = &rest_block.stmts;
        let loop_id = proc_macro2::Literal::usize_unsuffixed(self.next());
        let (terminates, speculate, independent) =
            (scope.terminates, scope.speculate, scope.independent);
        let function = &self.function;
        // Prefixes first (every prefix joined, then the rests), or streamed: each item's outcome
        // as soon as it and the earlier ones have finished, while later prefixes keep running.
        let join_and_loop = if par {
            quote! {
                let mut __psync_join = #krate::__private::join_all_bounded_caught(__psync_futures.into_iter(), #bound);
                #(#attrs)* #loop_label while let ::core::option::Option::Some(__psync_batch) =
                    #krate::__private::next_ready_in_order(&mut __psync_join).await
            }
        } else if streamed {
            quote! {
                let mut __psync_join = #krate::__private::join_all_bounded_caught(__psync_futures.into_iter(), #bound);
                #(#attrs)* #loop_label while let ::core::option::Option::Some(__psync_item) =
                    #krate::__private::next_in_order(&mut __psync_join).await
            }
        } else {
            quote! {
                let __psync_items = #krate::__private::join_all_bounded_caught(__psync_futures.into_iter(), #bound).await;
                #(#attrs)* #loop_label for __psync_item in __psync_items
            }
        };
        let loop_body = if par {
            // Each batch of ready items: unpacked in item order on this thread (its trace marks
            // too), then its rests run together; a prefix's panic resumes after the rests before it.
            quote! {{
                let mut __psync_ready = #krate::__private::Vec::new();
                let mut __psync_panic = ::core::option::Option::None;
                for __psync_item in __psync_batch {
                    #krate::__private::item_at(&#site);
                    match __psync_item {
                        ::core::result::Result::Ok(v) => {
                            let (#(#slot_idents,)* __psync_out) = v;
                            #krate::__private::rest_at::<#loop_k, #rest_count>(&#site);
                            __psync_ready.push(__psync_out.unwrap());
                        }
                        #[allow(unreachable_patterns)]
                        ::core::result::Result::Err(p) => {
                            __psync_panic = ::core::option::Option::Some(p);
                            break;
                        }
                    }
                }
                #krate::__private::par_rests(__psync_ready, &|#bindings| { #(#rest_stmts)* });
                if let ::core::option::Option::Some(p) = __psync_panic {
                    #krate::__private::resume(p);
                }
            }}
        } else {
            quote! {{
                #krate::__private::item_at(&#site);
                // An item's prefix that panicked: resumed at its turn, after the items before it.
                let (#(#slot_idents,)* __psync_out) = match __psync_item {
                    ::core::result::Result::Ok(v) => v,
                    #[allow(unreachable_patterns)]
                    ::core::result::Result::Err(p) => #krate::__private::resume(p),
                };
                #(#reraise)*
                #[allow(unused_mut)] let #bindings = __psync_out.unwrap();
                #krate::__private::rest_at::<#loop_k, #rest_count>(&#site);
                #(#rest_stmts)*
            }}
        };
        let prefetched_tokens = quote! {{
            #[allow(dead_code, non_upper_case_globals)]
            const #plan_name: &str = #plan;
            #[allow(non_upper_case_globals)]
            static #site: #krate::__private::Site =
                #krate::__private::Site(#plan_name, ::core::file!(), ::core::line!(), #function);
            #krate::__private::loop_at(&#site);
            let __psync_each = #krate::__private::over_at::<#loop_id, #terminates, #speculate, #independent, _, _, _>(&__psync_iter, async |#pat| { #chain });
            // The futures are created here, not in a generic helper, and before the await: rustc
            // can then prove the state held across the await `Send` even when items carry
            // lifetimes (`Box<dyn Trait + Send>`), which it cannot for an iterator adapter or a
            // helper's future.
            let __psync_futures: #krate::__private::Vec<_> = ::core::iter::IntoIterator::into_iter(__psync_iter)
                .map(|__psync_item| __psync_each(__psync_item))
                .collect();
            #join_and_loop #loop_body
            #krate::__private::loop_end(&#site);
        }};
        let tokens = match check {
            // Two items share a file one of them writes: the loop as written.
            Ok(Some(distinct)) => {
                let mut original = f.clone();
                original.expr = syn::parse_quote!(__psync_iter);
                original.attrs.retain(|a| {
                    !is_psync_attr(a, "independent")
                        && !is_psync_attr(a, "stream")
                        && !is_psync_attr(a, "par")
                });
                quote! {{
                    let __psync_iter: #krate::__private::Vec<_> =
                        ::core::iter::IntoIterator::into_iter(#iter).collect();
                    let __psync_distinct: bool = #distinct;
                    if __psync_distinct #prefetched_tokens else { #original }
                }}
            }
            _ => quote! {{
                let __psync_iter = #iter;
                #prefetched_tokens
            }},
        };
        let prefetched = prefix.iter().map(|n| n.label.clone()).collect();
        // A hoisted guard runs ahead only its condition and awaited statements: those lines.
        let guard_of = |n: &Node| {
            n.defs.iter().find_map(|(d, _)| {
                d.to_string()
                    .strip_prefix("__psync_g")
                    .and_then(|k| k.parse::<usize>().ok())
                    .and_then(|k| self.guard_lines.get(&k).cloned())
            })
        };
        self.loop_cols = prefix
            .iter()
            .flat_map(|n| n.defs.iter())
            .filter_map(|(d, _)| self.hoisted_spans.get(&d.to_string()).copied())
            .collect();
        self.loop_lines = prefix
            .iter()
            .flat_map(|n| {
                // A condition built by an earlier hoist has no position of its own: its line is
                // then the `if`'s first.
                guard_of(n).map_or_else(
                    || vec![(n.line, n.end_line)],
                    |ls| {
                        ls.into_iter()
                            .map(|(a, b)| {
                                if n.line <= a && b <= n.end_line {
                                    (a, b)
                                } else {
                                    (n.line, n.line)
                                }
                            })
                            .collect()
                    },
                )
            })
            .collect();
        // Iterations' prefetched calls run at once with each other's.
        let effects: Vec<Effect> = prefix.iter().flat_map(|n| n.effects.clone()).collect();
        self.loop_relies.clear();
        effects::relies(&effects, &effects, &mut self.loop_relies);
        Ok((
            syn::parse2(tokens).expect("psync::graph generated an invalid loop"),
            prefetched,
        ))
    }

    /// Split off the leading non-awaiting statements into a first loop, then prefetch the rest.
    fn fission(&mut self, f: &ExprForLoop) -> Option<(Expr, Vec<String>)> {
        if pat_has_ref(&f.pat) {
            return None;
        }
        let (pat, iter) = (&f.pat, &f.expr);
        let mut pattern = Vec::new();
        pat_idents(&f.pat, &mut pattern);
        self.fission_with(
            quote!(for #pat in #iter),
            &f.label,
            &f.attrs,
            &pattern,
            &f.body,
        )
    }

    /// Fission for a loop with the given header (`for p in e` or `while c`).
    fn fission_with(
        &mut self,
        head: TokenStream,
        loop_label: &Option<syn::Label>,
        attrs: &[syn::Attribute],
        pattern: &[(Ident, bool)],
        body: &Block,
    ) -> Option<(Expr, Vec<String>)> {
        // The first loop takes every statement before the first await; a leading `if`/`match`
        // whose branches await contributes just its condition.
        let mut stmts = body.stmts.clone();
        let mut first = Vec::new();
        let mut at = 0;
        while at < stmts.len() {
            let x = Exits::of_stmt(&stmts[at]);
            if x.blocker.is_some() {
                return None;
            }
            if x.awaits {
                let n = self.next();
                if let Some((cond, rewritten)) = hoist::condition(&stmts[at], n) {
                    first.push(cond);
                    stmts[at] = rewritten;
                }
                break;
            }
            first.push(stmts[at].clone());
            at += 1;
        }
        let rest: Vec<Stmt> = stmts.split_off(at);
        if first.is_empty() || rest.is_empty() {
            return None;
        }
        // The first loop now runs before the rest of every iteration, so the two parts must not
        // touch the same carried state (per-iteration names flow from one to the other).
        let mut local: Set = pattern.iter().map(|(i, _)| i.to_string()).collect();
        local.extend(bindings_in(body));
        let access = |stmts: &[Stmt]| {
            let mut acc = Access::default();
            for s in stmts {
                scan(
                    s.to_token_stream(),
                    &self.scope.mutable,
                    &self.scope.handles,
                    &mut acc,
                );
            }
            acc.rpaths.retain(|p| !is_local(&local, p));
            acc.wpaths.retain(|p| !is_local(&local, p));
            acc
        };
        let (a, b) = (access(&first), access(&rest));
        let b_all: Set = b.rpaths.union(&b.wpaths).cloned().collect();
        let independent = attrs.iter().any(|a| is_psync_attr(a, "independent"));
        if !independent
            && (conflict(&a.wpaths, &b_all).is_some() || conflict(&b.wpaths, &a.rpaths).is_some())
        {
            return None;
        }
        // The first part runs for every item before the rest of any: its writes must not run for
        // items sequential code would not reach, nor touch what the rest touches on a shared target.
        let (fa, fb) = (
            body_effects(&first, &self.scope.effects),
            body_effects(&rest, &self.scope.effects),
        );
        let speculate =
            self.scope.effects.speculate || attrs.iter().any(|a| is_psync_attr(a, "speculate"));
        if !speculate && terminates(body) && fa.iter().any(|e| e.real_write()) {
            return None;
        }
        let shared = |es: &[Effect]| -> Vec<Effect> {
            es.iter()
                .filter(|e| !e.target.mentions_any(&local))
                .cloned()
                .collect()
        };
        if !independent
            && (crate::effects::conflicts(&shared(&fa), &fb).is_some()
                || crate::effects::conflicts(&fa, &shared(&fb)).is_some())
        {
            return None;
        }

        // Values the rest needs from each item: the pattern's bindings and the first part's.
        let mut defined: Vec<(Ident, bool)> = pattern.to_vec();
        for s in &first {
            if let Stmt::Local(l) = s {
                pat_idents(&l.pat, &mut defined);
            }
        }
        let needed: Set = rest
            .iter()
            .flat_map(|s| mentions(s.to_token_stream()))
            .collect();
        let mut carry: Vec<(Ident, bool)> = Vec::new();
        for (id, m) in defined
            .into_iter()
            .filter(|(id, _)| needed.contains(&id.to_string()))
        {
            match carry.iter_mut().find(|(c, _)| *c == id) {
                Some(slot) => *slot = (id, m),
                None => carry.push((id, m)),
            }
        }

        // First loop: exits that end the whole loop stop it and are performed afterwards.
        let k = self.next();
        let pre_label = loop_label
            .as_ref()
            .map(|l| l.name.clone())
            .unwrap_or_else(|| {
                syn::Lifetime::new(&format!("'__psync_pre{k}"), proc_macro2::Span::call_site())
            });
        let krate = self.options.krate.clone();
        let first_written = first.clone();
        let mut rewriter = ExitRewriter::deferring(&pre_label, format!("p{k}"), &krate);
        for s in &mut first {
            rewriter.visit_stmt_mut(s);
        }
        let slots = rewriter.slots;
        let slot_idents = slots.idents();
        let names: Vec<&Ident> = carry.iter().map(|(i, _)| i).collect();
        let pats = carry
            .iter()
            .map(|(i, m)| if *m { quote!(mut #i) } else { quote!(#i) });
        let items = format_ident!("__psync_first{}", k);

        // Second loop: over the first loop's results; prefetch it like any `for` loop.
        let attrs: Vec<&syn::Attribute> = attrs.iter().collect();
        let second: ExprForLoop = syn::parse_quote! {
            #(#attrs)* #loop_label for (#(#pats,)*) in #items { #(#rest)* }
        };
        let (second, prefetched) = self.prefetch(&second).ok()?;
        // The certificate: the first loop is each item's carried part, run for every item first.
        if let Some(cert) = self.loop_cert.as_mut() {
            cert.carried = block_cert(&first_written, &local, &self.scope);
            cert.carried_exits = !slot_idents.is_empty();
            // The carried part's own bindings (`n/batch/$item`) are each item's own, as the
            // prefix's are.
            for w in &cert.carried.writes {
                if matches!(&w[..], [n, _, item] if n == "n" && item == "$item")
                    && !cert.own.contains(w)
                {
                    cert.own.push(w.clone());
                }
            }
            cert.dead = if slots.leaves_outward()
                || breaks_own_loop(&first_written, loop_label.as_ref().map(|l| &l.name))
            {
                Vec::new()
            } else {
                dead_places(&first_written, &cert.carried, &self.scope.owned)
            };
            cert.fission = true;
            cert.item_targets = item_targets(cert);
        }
        // Guesses in the carried part count as in the prefix and the rest.
        for st in &first_written {
            let line = line_of(st.span());
            let found = effects::of_stmt(st, &self.scope.effects).guessed;
            self.loop_guessed
                .extend(found.into_iter().map(|g| (line, g)));
        }
        let reraise = slots.reraise(&krate, None);
        let tokens = quote! {{
            #(let mut #slot_idents = ::core::option::Option::None;)*
            let #items = {
                let mut __psync_v = #krate::__private::Vec::new();
                #pre_label: #head {
                    #(#first)*
                    __psync_v.push((#(#names,)*));
                }
                __psync_v
            };
            #second
            #reraise
        }};
        Some((
            syn::parse2(tokens).expect("psync::graph generated an invalid loop fission"),
            prefetched,
        ))
    }

    /// Split a loop body (or a guarded branch) into the statements that may run ahead of earlier
    /// iterations and the rest.
    ///
    /// Bindings and awaits are taken from the front of the body. Further on, an awaited statement
    /// may still join if nothing left behind before it could exit the iteration or touches what it
    /// touches. Awaits inside a scrutinee, call arguments or an `if` branch are hoisted out first.
    fn take_prefix(
        &mut self,
        body: Vec<Stmt>,
        allow_guard: bool,
        scope: &LoopScope,
    ) -> (Vec<Node>, Vec<Stmt>) {
        let mut prefix: Vec<Node> = Vec::new();
        let mut rest: Vec<Stmt> = Vec::new();
        let mut behind = Vec::<Node>::new();
        let mut blocked = false;
        let mut body = body.into_iter();
        while let Some(stmt) = body.next() {
            // `if c { ..; continue; }` then awaited work: run that work ahead when `!c`.
            if !blocked
                && allow_guard
                && let Some(c) = exit_guard(&stmt)
                && behind.is_empty()
            {
                let after: Vec<Stmt> = body.by_ref().collect();
                match self.invert_guard(c, after.clone(), scope) {
                    Some((guard, unpack))
                        if scope
                            .refuses(&guard)
                            .map(|why| self.refusal.get_or_insert(why))
                            .is_none() =>
                    {
                        prefix.push(guard);
                        rest.push(stmt);
                        rest.extend(unpack);
                    }
                    _ => {
                        rest.push(stmt);
                        rest.extend(after);
                    }
                }
                break;
            }
            if !blocked
                && let Some((nodes, replacement)) = self.prefix_candidate(&stmt, allow_guard, scope)
                && nodes.iter().all(|n| match scope.refuses(n) {
                    Some(why) => {
                        self.refusal.get_or_insert(why);
                        false
                    }
                    None => true,
                })
                && nodes.iter().all(|n| {
                    behind
                        .iter()
                        .all(|b| crate::schedule::depends(b, n).is_none())
                })
                && (rest.is_empty() || nodes.iter().any(|n| n.awaits))
            {
                prefix.extend(nodes);
                rest.extend(replacement);
                continue;
            }
            match classify(&stmt, &self.scope, false) {
                Class::Node(n) => {
                    blocked |= n.exits;
                    behind.push(*n);
                }
                Class::Barrier(_) => blocked = true,
            }
            rest.push(stmt);
        }
        // Cheap leading bindings only belong in the prefix if an await there needs them.
        while prefix.last().is_some_and(|n| !n.awaits) {
            let n = prefix.pop().expect("non-empty");
            rest.insert(0, n.stmt);
        }
        (prefix, rest)
    }

    /// For an exit guard `if c { ..; continue; }` with pure `c`, take the awaited prefix of the
    /// statements after it, guarded by `!c`: returns the prefix node
    /// `let g = if c { None } else { Some(<prefix chain>) };` and the statements that replace
    /// `after` (unpacking `g`, which is `Some` once the guard has not exited).
    fn invert_guard(
        &mut self,
        cond: &Expr,
        after: Vec<Stmt>,
        scope: &LoopScope,
    ) -> Option<(Node, Vec<Stmt>)> {
        let (inner, inner_rest) = self.take_prefix(after, false, scope);
        if inner.is_empty() {
            return None;
        }
        let needed: Set = inner_rest
            .iter()
            .flat_map(|s| mentions(s.to_token_stream()))
            .collect();
        let k = self.next();
        // What the guard runs ahead: its condition and the awaited statements it took; the
        // original `if c { ..; continue }` stays in the body.
        let mut lines = vec![(
            crate::classify::line_of(cond.span()),
            crate::classify::end_line_of(cond.span()),
        )];
        lines.extend(inner.iter().map(|n| (n.line, n.end_line)));
        self.guard_lines.insert(k, lines);
        let krate = self.options.krate.clone();
        let members: Vec<&Node> = inner.iter().collect();
        let code = chain_code(&krate, &self.scope.fresh, &members, &needed, k, &[]);
        let (g, gout) = (
            format_ident!("__psync_g{}", k),
            format_ident!("__psync_gout{}", k),
        );
        let body = &code.body;
        let guard: Stmt = syn::parse_quote_spanned! {cond.span()=>
            let #g = if #cond { ::core::option::Option::None } else { ::core::option::Option::Some({ #body }) };
        };
        let mut node = match classify(&guard, &self.scope, true) {
            Class::Node(n) if !n.effect && n.awaits => *n,
            _ => return None,
        };
        // The node stands for the guard and the statements it took, so it spans them all.
        node.end_line = inner
            .iter()
            .map(|n| n.end_line)
            .fold(node.end_line, usize::max);
        let slot_idents = code.slot_idents();
        let reraise = code.slots.iter().map(|s| s.reraise(&krate, None));
        let bindings = code.binding_pattern();
        let mut unpack: Vec<Stmt> = syn::parse_quote! {
            let ::core::option::Option::Some((#(#slot_idents,)* #gout)) = #g else {
                unreachable!("the guard did not exit, so its condition was false")
            };
            #(#reraise)*
            #[allow(unused_mut)] let #bindings = #gout.unwrap();
        };
        unpack.extend(inner_rest);
        Some((node, unpack))
    }

    /// The prefix nodes a statement contributes, and what stays in the body in its place.
    fn prefix_candidate(
        &mut self,
        stmt: &Stmt,
        allow_guard: bool,
        scope: &LoopScope,
    ) -> Option<(Vec<Node>, Option<Stmt>)> {
        let movable = |class: Class| match class {
            Class::Node(n) if !n.effect => Some(*n),
            _ => None,
        };
        if let Some(n) = movable(classify(stmt, &self.scope, true)) {
            return Some((vec![n], None));
        }
        let n = self.next();
        if let Some((value, rewritten)) = hoist::scrutinee(stmt, n) {
            let node = movable(classify(&value, &self.scope, true)).filter(|n| n.awaits)?;
            return Some((vec![node], Some(rewritten)));
        }
        if let Some((values, rewritten)) = hoist::operands(stmt, &mut self.fresh) {
            for v in &values {
                if let Stmt::Local(l) = v
                    && let syn::Pat::Ident(p) = &l.pat
                    && let Some(init) = &l.init
                {
                    self.hoisted_spans.insert(
                        p.ident.to_string(),
                        crate::classify::span_of(init.expr.span()),
                    );
                }
            }
            let nodes: Option<Vec<Node>> = values
                .iter()
                .map(|v| movable(classify(v, &self.scope, true)))
                .collect();
            return nodes
                .filter(|ns| ns.iter().any(|n| n.awaits))
                .map(|ns| (ns, Some(rewritten)));
        }
        if allow_guard && let Some((guard, rewritten)) = self.hoist_guard(stmt, scope) {
            let node = movable(classify(&guard, &self.scope, true)).filter(|n| n.awaits)?;
            return Some((vec![node], Some(rewritten)));
        }
        None
    }

    /// `if c { <awaited prefix>; rest } else { .. }` becomes a prefix binding
    /// `let g = if c { Some(<prefix chain>) } else { None };` and the statement
    /// `if let Some(..) = g { <re-raise exits>; rest } else { .. }`.
    /// Outside loops: split `if c { let x = f.await?; rest }` into a guarded statement running the
    /// branch's leading awaited work (`let g = if c { Some(..) } else { None };`) and the branch's
    /// remainder, so that work can overlap with the statements before the `if`.
    pub(crate) fn hoist_branch(&mut self, stmt: &Stmt) -> Option<(Stmt, Stmt)> {
        self.hoist_guard(stmt, &LoopScope::straight())
    }

    fn hoist_guard(&mut self, stmt: &Stmt, scope: &LoopScope) -> Option<(Stmt, Stmt)> {
        let Stmt::Expr(Expr::If(i), semi) = stmt else {
            return None;
        };
        // `#[cfg(x)] if c { .. }`: a guard run ahead of the `if` would not carry the attribute.
        if hoist::has_foreign_attrs(stmt) {
            return None;
        }
        let cond = Exits::of(&i.cond);
        if cond.awaits || cond.exits || cond.blocker.is_some() || yields_value(&i.then_branch) {
            return None;
        }
        let (inner, inner_rest) = self.take_prefix(i.then_branch.stmts.clone(), false, scope);
        if inner.is_empty() {
            return None;
        }
        // The guard runs the prefix ahead of the statement, so a value it may move on a path that
        // leaves (`return retain(x).await`) is moved on a path rustc cannot see always leaves: a
        // later use of `x` fails to compile (E0382). Such a branch stays whole. A move on a path
        // that does not leave is of a `Copy` value if `x` is used after it (`Ok(d)`, then `d`), or
        // the code would not compile as written either.
        let own: Set = inner
            .iter()
            .flat_map(|n| n.defs.iter().map(|(d, _)| d.to_string()))
            .collect();
        let leaves =
            |n: &Node| mentions_keyword(n.stmt.to_token_stream(), &["return", "break", "continue"]);
        if inner
            .iter()
            .any(|n| leaves(n) && n.acc.moves().any(|x| !own.contains(x)))
        {
            return None;
        }
        let mut bound_by_cond = Vec::new();
        if let Expr::Let(l) = &*i.cond {
            pat_idents(&l.pat, &mut bound_by_cond);
        }
        let needed: Set = inner_rest
            .iter()
            .flat_map(|s| mentions(s.to_token_stream()))
            .collect();
        let k = self.next();
        let mut lines = vec![(
            crate::classify::line_of(i.cond.span()),
            crate::classify::end_line_of(i.cond.span()),
        )];
        lines.extend(inner.iter().map(|n| (n.line, n.end_line)));
        self.guard_lines.insert(k, lines);
        let krate = self.options.krate.clone();
        let members: Vec<&Node> = inner.iter().collect();
        let code = chain_code(
            &krate,
            &self.scope.fresh,
            &members,
            &needed,
            k,
            &bound_by_cond,
        );
        let (g, gout) = (
            format_ident!("__psync_g{}", k),
            format_ident!("__psync_gout{}", k),
        );
        let (cond, body) = (&i.cond, &code.body);
        let guard: Stmt = syn::parse_quote_spanned! {stmt.span()=>
            let #g = if #cond { ::core::option::Option::Some({ #body }) } else { ::core::option::Option::None };
        };
        let slot_idents = code.slot_idents();
        let reraise = code.slots.iter().map(|s| s.reraise(&krate, None));
        let bindings = code.binding_pattern();
        let else_branch = i.else_branch.as_ref().map(|(_, e)| quote!(else #e));
        let rewritten: Expr = syn::parse_quote! {
            if let ::core::option::Option::Some((#(#slot_idents,)* #gout)) = #g {
                #(#reraise)*
                #[allow(unused_mut)] let #bindings = #gout.unwrap();
                #(#inner_rest)*
            } #else_branch
        };
        Some((guard, Stmt::Expr(rewritten, *semi)))
    }
}

/// Whether `tokens` contain one of `keywords`, at any depth.
fn mentions_keyword(tokens: proc_macro2::TokenStream, keywords: &[&str]) -> bool {
    tokens.into_iter().any(|tt| match tt {
        proc_macro2::TokenTree::Ident(i) => keywords.iter().any(|k| i == k),
        proc_macro2::TokenTree::Group(g) => mentions_keyword(g.stream(), keywords),
        _ => false,
    })
}

// ANCHOR: total-methods
/// Methods whose call on a total receiver neither panics nor touches anything: what a file
/// path is usually built with.
const TOTAL_METHODS: &[&str] = &[
    "clone",
    "to_string",
    "to_owned",
    "as_ref",
    "as_str",
    "as_path",
    "as_os_str",
    "to_path_buf",
    "join",
    "with_extension",
    "with_file_name",
    "path",
];
// ANCHOR_END: total-methods

/// An expression that can be evaluated once more, ahead of the loop, for every item: it has no
/// effect and cannot panic (no indexing, no arithmetic, no unknown call).
pub(crate) fn total(e: &Expr) -> bool {
    match e {
        Expr::Lit(_) | Expr::Path(_) => true,
        Expr::Field(f) => total(&f.base),
        Expr::Reference(r) => r.mutability.is_none() && total(&r.expr),
        Expr::Paren(p) => total(&p.expr),
        Expr::Group(g) => total(&g.expr),
        Expr::MethodCall(m) => {
            TOTAL_METHODS.contains(&m.method.to_string().as_str())
                && total(&m.receiver)
                && m.args.iter().all(total)
        }
        Expr::Call(c) => {
            let Expr::Path(p) = &*c.func else {
                return false;
            };
            let s: Vec<String> = p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            matches!(
                s.iter().map(String::as_str).collect::<Vec<_>>()[..],
                [.., "Path" | "OsStr", "new"] | [.., "PathBuf" | "OsString" | "String", "from"]
            ) && c.args.len() == 1
                && c.args.iter().all(total)
        }
        Expr::Macro(m) if m.mac.path.is_ident("format") => {
            use syn::parse::Parser;
            let Ok(args) = syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated
                .parse2(m.mac.tokens.clone())
            else {
                return false;
            };
            let mut args = args.iter();
            matches!(
                args.next(),
                Some(Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(_),
                    ..
                }))
            ) && args.all(|a| match a {
                Expr::Assign(a) => total(&a.right),
                a => total(a),
            })
        }
        _ => false,
    }
}

/// Replace the names bound by `lets` in `tokens` with their values, in parentheses.
pub(crate) fn substitute(
    tokens: TokenStream,
    lets: &std::collections::HashMap<String, TokenStream>,
) -> TokenStream {
    use proc_macro2::{Delimiter, Group, TokenTree};
    let trees: Vec<TokenTree> = tokens.into_iter().collect();
    let punct =
        |t: Option<&TokenTree>, c: char| matches!(t, Some(TokenTree::Punct(p)) if p.as_char() == c);
    let mut out = TokenStream::new();
    for (i, t) in trees.iter().enumerate() {
        let (prev, next) = (
            i.checked_sub(1).and_then(|j| trees.get(j)),
            trees.get(i + 1),
        );
        match t {
            TokenTree::Ident(id)
                if lets.contains_key(&id.to_string())
                    && !punct(prev, '.')
                    && !punct(prev, ':')
                    && !punct(next, ':')
                    && !punct(next, '!')
                    && (!punct(next, '=') || punct(trees.get(i + 2), '=')) =>
            {
                out.extend([TokenTree::Group(Group::new(
                    Delimiter::Parenthesis,
                    lets[&id.to_string()].clone(),
                ))]);
            }
            TokenTree::Group(g) => {
                let mut ng = Group::new(g.delimiter(), substitute(g.stream(), lets));
                ng.set_span(g.span());
                out.extend([TokenTree::Group(ng)]);
            }
            t => out.extend([t.clone()]),
        }
    }
    out
}

/// Every name a pattern binds, with repetitions (`visit` sees each binding once).
fn binding_counts(
    body: &Block,
    pattern: &[(Ident, bool)],
) -> std::collections::HashMap<String, usize> {
    struct V(std::collections::HashMap<String, usize>);
    impl<'ast> syn::visit::Visit<'ast> for V {
        fn visit_pat_ident(&mut self, p: &'ast syn::PatIdent) {
            *self.0.entry(p.ident.to_string()).or_default() += 1;
            syn::visit::visit_pat_ident(self, p);
        }
    }
    let mut v = V(Default::default());
    for (i, _) in pattern {
        *v.0.entry(i.to_string()).or_default() += 1;
    }
    syn::visit::Visit::visit_block(&mut v, body);
    v.0
}

/// The runtime check that the items of a prefetched loop name different files.
///
/// Prefetching runs the prefix of later items before the rest of earlier ones, which is safe when
/// each item touches its own files. When the files depend on the item (`fs::write(dir.join(name))`),
/// the generated code first evaluates every such path for every item and runs the loop as
/// written when two items share one and either writes it. `Ok(None)`: nothing to check;
/// `Err(why)`: a path cannot be evaluated ahead, so distinct items are assumed, as before.
#[allow(clippy::too_many_arguments)]
fn target_check(
    compare: &crate::gates::Compare,
    f: &ExprForLoop,
    pattern: &[(Ident, bool)],
    prefix: &[Node],
    rest: &[Stmt],
    scope: &LoopScope,
    config: &effects::Config,
    par: bool,
) -> Result<Option<TokenStream>, String> {
    let (pat, body, krate) = (&*f.pat, &f.body, compare.krate);
    if scope.independent {
        return Ok(None);
    }
    // Files, HTTP URLs and Redis keys: the targets the runtime can compare.
    let per_item =
        |e: &&Effect| crate::gates::how(e).is_some() && e.target.mentions_any(&scope.local);
    let ahead: Vec<&Effect> = prefix
        .iter()
        .flat_map(|n| &n.effects)
        .filter(per_item)
        .collect();
    let rest_effects = body_effects(rest, config);
    let behind: Vec<&Effect> = rest_effects
        .iter()
        .filter(per_item)
        .filter(|e| e.writes())
        .collect();
    let keyed: Vec<&Effect> = ahead.iter().chain(&behind).copied().collect();
    // Rests on threads: two items' rests meet too, so their targets are compared even when the
    // prefix touches none.
    if (ahead.is_empty() && !par) || !keyed.iter().any(|e| e.writes()) {
        return Ok(None);
    }
    // In a pattern that is not a plain name, `mut` cannot bind through the reference the check
    // matches against.
    if !matches!(pat, syn::Pat::Ident(_)) && pattern.iter().any(|(_, m)| *m) {
        return Err("the loop pattern binds `mut`".into());
    }
    // `let p = dir.join(name);` in the body: `p` stands for its value, if it is bound only there.
    let counts = binding_counts(body, pattern);
    let mut lets: std::collections::HashMap<String, TokenStream> = Default::default();
    for s in &body.stmts {
        let Stmt::Local(l) = s else { continue };
        let p = match &l.pat {
            syn::Pat::Type(t) => &*t.pat,
            p => p,
        };
        if let (syn::Pat::Ident(id), Some(init)) = (p, &l.init)
            && id.by_ref.is_none()
            && id.subpat.is_none()
            && init.diverge.is_none()
            && counts.get(&id.ident.to_string()) == Some(&1)
        {
            let value = substitute(init.expr.to_token_stream(), &lets);
            if syn::parse2::<Expr>(value.clone()).is_ok_and(|e| total(&e)) {
                lets.insert(id.ident.to_string(), value);
            }
        }
    }
    let names: Set = pattern.iter().map(|(i, _)| i.to_string()).collect();
    let mut keys = Vec::new();
    for e in keyed {
        let Some(source) = &e.source else {
            return Err(format!("the path of `{}` is not in the source", e.op));
        };
        let Ok(tokens) = source.parse::<TokenStream>() else {
            return Err(format!("the path `{source}` does not parse"));
        };
        let value = substitute(tokens, &lets);
        let Ok(expr) = syn::parse2::<Expr>(value) else {
            return Err(format!("the path `{source}` does not parse"));
        };
        if !total(&expr) {
            return Err(format!(
                "the path `{source}` may panic or have effects when evaluated ahead"
            ));
        }
        let used = mentions(expr.to_token_stream());
        if let Some(n) = used
            .iter()
            .find(|n| scope.local.contains(*n) && !names.contains(*n))
        {
            return Err(format!(
                "the path `{source}` depends on `{n}`, computed in the body"
            ));
        }
        let writes = e.writes();
        let how = crate::gates::how(e).unwrap_or(crate::gates::How::Key);
        let target = compare.item(&expr, how);
        keys.push(quote!((#target, #writes)));
    }
    let keys = keys.into_iter();
    // Each item's targets are compared with every earlier item's: two overlap, and either
    // writes, and the loop runs as written. Targets of one item never conflict with each other
    // here: an item runs in order.
    Ok(Some(quote! {{
        let mut __psync_seen =
            ::std::vec::Vec::<(#krate::__private::ItemTarget, bool)>::new();
        __psync_iter.iter().all(|__psync_r| {
            #[allow(unused_variables, unused_mut)]
            let #pat = __psync_r;
            let __psync_mine = [#(#keys),*];
            let __psync_ok = __psync_mine.iter().all(|(k, w)| {
                __psync_seen
                    .iter()
                    .all(|(s, sw)| !((*w || *sw) && k.overlaps(s)))
            });
            __psync_seen.extend(__psync_mine);
            __psync_ok
        })
    }}))
}

/// The places of the carried part's writes that die when the function exits (`dead`): those of a
/// parameter the function owns (`Scope::owned`), unless a `return` or a `?` in the carried part
/// mentions it, and so may move its value out. Only an exit of the function ends them, so the
/// caller keeps this empty when the carried part can leave the loop by `break` or `continue`.
fn dead_places(first: &[Stmt], carried: &crate::CertNode, owned: &Set) -> Vec<Vec<String>> {
    struct Escapes(Vec<String>);
    impl<'ast> syn::visit::Visit<'ast> for Escapes {
        fn visit_expr_return(&mut self, r: &'ast syn::ExprReturn) {
            if let Some(e) = &r.expr {
                self.0.extend(idents_of(e));
            }
            syn::visit::visit_expr_return(self, r);
        }
        fn visit_expr_try(&mut self, t: &'ast syn::ExprTry) {
            self.0.extend(idents_of(&t.expr));
            syn::visit::visit_expr_try(self, t);
        }
    }
    fn idents_of(e: &Expr) -> Vec<String> {
        fn walk(t: TokenStream, out: &mut Vec<String>) {
            for t in t {
                match t {
                    proc_macro2::TokenTree::Ident(i) => out.push(i.to_string()),
                    proc_macro2::TokenTree::Group(g) => walk(g.stream(), out),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(e.to_token_stream(), &mut out);
        out
    }
    let mut escapes = Escapes(Vec::new());
    for st in first {
        syn::visit::Visit::visit_stmt(&mut escapes, st);
    }
    let mut dead: Vec<Vec<String>> = Vec::new();
    for w in &carried.writes {
        if let [kind, name, ..] = &w[..]
            && (kind == "n" || kind == "p")
            && owned.contains(name)
            && !escapes.0.contains(name)
        {
            let place = vec![kind.clone(), name.clone()];
            if !dead.contains(&place) {
                dead.push(place);
            }
        }
    }
    dead
}

/// A `break` in `first` that ends the loop labeled `label` (or, unlabeled, the loop `first` is
/// the body of): the function goes on after it.
fn breaks_own_loop(first: &[Stmt], label: Option<&syn::Lifetime>) -> bool {
    struct Breaks<'l> {
        label: Option<&'l syn::Lifetime>,
        depth: usize,
        found: bool,
    }
    impl<'ast> syn::visit::Visit<'ast> for Breaks<'_> {
        fn visit_expr_break(&mut self, b: &'ast syn::ExprBreak) {
            let own = match &b.label {
                None => self.depth == 0,
                Some(l) => self.label.is_some_and(|o| o.ident == l.ident),
            };
            self.found |= own;
            syn::visit::visit_expr_break(self, b);
        }
        fn visit_expr_for_loop(&mut self, f: &'ast ExprForLoop) {
            self.depth += 1;
            syn::visit::visit_expr_for_loop(self, f);
            self.depth -= 1;
        }
        fn visit_expr_while(&mut self, w: &'ast syn::ExprWhile) {
            self.depth += 1;
            syn::visit::visit_expr_while(self, w);
            self.depth -= 1;
        }
        fn visit_expr_loop(&mut self, l: &'ast syn::ExprLoop) {
            self.depth += 1;
            syn::visit::visit_expr_loop(self, l);
            self.depth -= 1;
        }
        // A closure's or async block's `break` is not this loop's.
        fn visit_expr_closure(&mut self, _: &'ast syn::ExprClosure) {}
        fn visit_expr_async(&mut self, _: &'ast syn::ExprAsync) {}
    }
    let mut v = Breaks {
        label,
        depth: 0,
        found: false,
    };
    for st in first {
        syn::visit::Visit::visit_stmt(&mut v, st);
    }
    v.found
}

/// Whether tokens hold an `.await` (outside nested closures and async blocks too: conservative).
/// The tokens may leave the code around them: `?`, `return`, `break` or `continue`.
fn has_jump(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|t| match t {
        proc_macro2::TokenTree::Ident(i) => i == "return" || i == "break" || i == "continue",
        proc_macro2::TokenTree::Punct(p) => p.as_char() == '?',
        proc_macro2::TokenTree::Group(g) => has_jump(g.stream()),
        _ => false,
    })
}

fn has_await(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|t| match t {
        proc_macro2::TokenTree::Ident(i) => i == "await",
        proc_macro2::TokenTree::Group(g) => has_await(g.stream()),
        _ => false,
    })
}
