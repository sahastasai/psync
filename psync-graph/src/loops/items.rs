//! Per-item code: total expressions, substituting an item's bindings, and the run-time check that
//! two items' targets differ.

use super::*;

/// Whether `tokens` contain one of `keywords`, at any depth.
pub(super) fn mentions_keyword(tokens: proc_macro2::TokenStream, keywords: &[&str]) -> bool {
    tokens.into_iter().any(|tt| match tt {
        proc_macro2::TokenTree::Ident(i) => keywords.iter().any(|k| i == k),
        proc_macro2::TokenTree::Group(g) => mentions_keyword(g.stream(), keywords),
        _ => false,
    })
}

// ANCHOR: total-methods
/// Methods whose call on a total receiver neither panics nor touches anything: what a file
/// path is usually built with.
pub(super) const TOTAL_METHODS: &[&str] = &[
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
pub(super) fn binding_counts(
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
pub(super) fn target_check(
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
pub(super) fn dead_places(
    first: &[Stmt],
    carried: &crate::CertNode,
    owned: &Set,
) -> Vec<Vec<String>> {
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
    pub(super) fn idents_of(e: &Expr) -> Vec<String> {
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
pub(super) fn breaks_own_loop(first: &[Stmt], label: Option<&syn::Lifetime>) -> bool {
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
pub(super) fn has_jump(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|t| match t {
        proc_macro2::TokenTree::Ident(i) => i == "return" || i == "break" || i == "continue",
        proc_macro2::TokenTree::Punct(p) => p.as_char() == '?',
        proc_macro2::TokenTree::Group(g) => has_jump(g.stream()),
        _ => false,
    })
}

pub(super) fn has_await(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|t| match t {
        proc_macro2::TokenTree::Ident(i) => i == "await",
        proc_macro2::TokenTree::Group(g) => has_await(g.stream()),
        _ => false,
    })
}
