//! Runtime checks of computed targets in straight-line code: file paths, HTTP URLs, Redis keys.
//!
//! `fs::write(&a, ..)` and `fs::read(&b)` conflict when the macro cannot tell `a` from `b`. When
//! both paths can be evaluated at the start of the region (they are total and depend on nothing
//! the region binds or anything `mut`), the region is scheduled as if differently written paths
//! named different files, and each dependency that drops is kept at run time instead: the paths
//! are compared at the start of the region, and when they overlap, the later chain waits for the
//! earlier one to end before it starts ([`crate::__private`]'s `Gate`).
//!
//! The same holds for an HTTP request's URL (`request(Method::PUT, url)`), compared by path
//! segments as files are, and for a Redis command's key (`redis::cmd("SET").arg(k)`), compared
//! for equality. A URL or key whose type has no `Display` cannot be compared, and always counts
//! as overlapping.

use crate::access::{Set, mentions};
use crate::classify::Node;
use crate::effects::{Domain, Effect, Target, conflict};
use crate::loops::{substitute, total};
use crate::schedule::{Plan, depends, plan};
use proc_macro2::TokenStream;
use quote::{ToTokens, format_ident, quote};
use std::collections::HashMap;
use syn::{Expr, Stmt};

/// A gate: chain `waits` starts only after chain `on` ends, when `cond` (a `bool` computed at the
/// start of the region) is true. `cond` compares at least one pair of targets: a gate is built
/// only by [`Gate::new`], from [`Compared`], which cannot be empty. A gate that compares nothing
/// would order nothing, yet mark the pair as gated for `cargo psync check`.
pub(crate) struct Gate {
    pub on: usize,
    pub waits: usize,
    pub cond: proc_macro2::Ident,
    /// How many pairs `cond` compares: at least one.
    pub pairs: std::num::NonZeroUsize,
}

/// The pairs of targets one gate compares: at least one.
pub(crate) struct Compared {
    first: (Expr, Expr, How),
    rest: Pairs,
}

impl Compared {
    /// `None` for no pairs: there is nothing to compare, so nothing to gate.
    pub(crate) fn new(mut pairs: Pairs) -> Option<Self> {
        (!pairs.is_empty()).then(|| {
            let first = pairs.remove(0);
            Compared { first, rest: pairs }
        })
    }

    fn iter(&self) -> impl Iterator<Item = &(Expr, Expr, How)> {
        std::iter::once(&self.first).chain(&self.rest)
    }

    fn len(&self) -> std::num::NonZeroUsize {
        std::num::NonZeroUsize::MIN.saturating_add(self.rest.len())
    }
}

impl Gate {
    /// The gate, and the statement computing its condition: true when any pair overlaps.
    fn new(
        on: usize,
        waits: usize,
        cond: proc_macro2::Ident,
        compared: &Compared,
        compare: &Compare,
    ) -> (Gate, Stmt) {
        let tests = compared.iter().map(|(a, b, h)| compare.test(a, b, *h));
        let stmt = syn::parse_quote!(let #cond: bool = false #(|| #tests)*;);
        let pairs = compared.len();
        (
            Gate {
                on,
                waits,
                cond,
                pairs,
            },
            stmt,
        )
    }
}

/// How two targets of one kind are compared at run time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum How {
    /// File paths: overlap when one is the other or a directory containing it.
    Path,
    /// HTTP URLs: the same, on the path after the host, without query or fragment.
    Url,
    /// Redis keys: overlap when equal.
    Key,
}

/// Pairs of keys, one from each of two statements, compared at run time.
type Pairs = Vec<(Expr, Expr, How)>;

/// How generated code compares targets at run time.
pub(crate) struct Compare<'a> {
    /// Path to the psync crate.
    pub krate: &'a TokenStream,
    /// `owned_files`: files are compared by identity (inode, resolved path), not path text.
    pub owned_files: bool,
}

impl Compare<'_> {
    /// The text of a URL or key, `None` at run time when its type has no `Display`.
    fn text(&self, e: &Expr) -> TokenStream {
        let krate = self.krate;
        quote!({
            #[allow(unused_imports)]
            use #krate::__private::{KeyText as _, NoKeyText as _};
            (&#krate::__private::Key(&(#e))).text()
        })
    }

    /// The test that `a` and `b`, compared as `how`, may be one target.
    fn test(&self, a: &Expr, b: &Expr, how: How) -> TokenStream {
        let (krate, ta, tb) = (self.krate, self.text(a), self.text(b));
        match how {
            How::Path if self.owned_files => quote!(#krate::__private::files_overlap(&(#a), &(#b))),
            How::Path => quote!(__psync_overlap(&(#a), &(#b))),
            How::Url => quote!(#krate::__private::urls_overlap(#ta, #tb)),
            How::Key => quote!(#krate::__private::keys_overlap(#ta, #tb)),
        }
    }

    /// One target of a loop item, for the per-item check.
    pub fn item(&self, e: &Expr, how: How) -> TokenStream {
        let (krate, text) = (self.krate, self.text(e));
        match how {
            How::Path if self.owned_files => quote!(#krate::__private::ItemTarget::file(&(#e))),
            How::Path => quote!(#krate::__private::ItemTarget::path(&(#e))),
            How::Url => quote!(#krate::__private::ItemTarget::Url(#text)),
            How::Key => quote!(#krate::__private::ItemTarget::Key(#text)),
        }
    }
}

/// Under `owned_files`, two path spellings may name one file (a symlink, a hard link): the
/// nodes with every file target widened to any file. Planning these orders every pair of file
/// effects; [`relax`] then compares the paths that differ by text at run time, by identity.
pub(crate) fn widen_files(nodes: &[Node]) -> Vec<Node> {
    let mut wide = nodes.to_vec();
    let files = wide.iter_mut().flat_map(|n| n.effects.iter_mut());
    for e in files.filter(|e| e.domain == Domain::Fs) {
        e.target = widen(&e.target);
    }
    wide
}

/// A target that may alias any other (`Expr` is compared with nothing), shown as before.
fn widen(t: &Target) -> Target {
    match t {
        Target::Literal(_) | Target::Prefixed(..) | Target::Template(..) => {
            Target::Expr(t.shown(), t.names().cloned().unwrap_or_default())
        }
        other => other.clone(),
    }
}

/// How an effect's target can be compared at run time, if it can.
pub(crate) fn how(e: &Effect) -> Option<How> {
    if e.domain == Domain::Fs {
        Some(How::Path)
    } else if matches!(e.target, Target::Any) {
        // A POST or an unknown command: anything, whatever its argument.
        None
    } else if e.op.starts_with("HTTP ") {
        Some(How::Url)
    } else if e.op.starts_with("redis ") {
        Some(How::Key)
    } else {
        None
    }
}

/// The relaxed schedule, the gates that keep it sequentially consistent, and the statements that
/// compute their conditions; `None` when there is nothing to gain or a gate cannot be placed.
pub(crate) fn relax(
    nodes: &[Node],
    strict: &[Node],
    mutable: &Set,
    ids: &mut usize,
    compare: &Compare,
) -> Option<(Plan, Vec<Gate>, Vec<Stmt>)> {
    // Every name the region binds, with repetitions.
    let mut bound: HashMap<String, usize> = HashMap::new();
    for n in nodes {
        for (i, _) in &n.defs {
            *bound.entry(i.to_string()).or_default() += 1;
        }
    }
    // `let p = dir.join("a");` in the region: `p` stands for its value.
    let mut lets: HashMap<String, TokenStream> = HashMap::new();
    for n in nodes {
        let Stmt::Local(l) = &n.stmt else { continue };
        let p = match &l.pat {
            syn::Pat::Type(t) => &*t.pat,
            p => p,
        };
        if let (syn::Pat::Ident(id), Some(init)) = (p, &l.init)
            && id.by_ref.is_none()
            && id.mutability.is_none()
            && id.subpat.is_none()
            && init.diverge.is_none()
            && bound.get(&id.ident.to_string()) == Some(&1)
        {
            let value = substitute(init.expr.to_token_stream(), &lets);
            if syn::parse2::<Expr>(value.clone()).is_ok_and(|e| total(&e)) {
                lets.insert(id.ident.to_string(), value);
            }
        }
    }
    // The key of each file effect whose path can be evaluated at the start of the region.
    let key = |source: &Option<String>| -> Option<Expr> {
        let tokens: TokenStream = source.as_ref()?.parse().ok()?;
        let expr: Expr = syn::parse2(substitute(tokens, &lets)).ok()?;
        let used = mentions(expr.to_token_stream());
        (total(&expr)
            && !used
                .iter()
                .any(|n| bound.contains_key(n) || mutable.contains(n)))
        .then_some(expr)
    };
    let keys: Vec<Vec<Option<(Expr, How)>>> = nodes
        .iter()
        .map(|n| {
            n.effects
                .iter()
                .map(|e| Some((key(&e.source)?, how(e)?)))
                .collect()
        })
        .collect();
    if keys.iter().flatten().filter(|k| k.is_some()).count() < 2 {
        return None;
    }
    // Differently written keys stand for different files; the same key, for the same file. A
    // literal path keeps its target: two literals already compare exactly, and a literal against
    // a computed path still differs here, so that pair is compared at run time.
    let mut relaxed: Vec<Node> = nodes.to_vec();
    for (n, ks) in relaxed.iter_mut().zip(&keys) {
        for (e, k) in n.effects.iter_mut().zip(ks) {
            if matches!(e.target, Target::Literal(_)) {
                continue;
            }
            if let Some((k, _)) = k {
                e.target =
                    Target::Literal(format!("`{}` (compared at run time)", k.to_token_stream()));
            }
        }
    }
    // Each dependency that dropped must have been only through keyed effect pairs.
    type Dropped = (usize, usize, Pairs);
    let mut dropped: Vec<Dropped> = Vec::new();
    for j in 0..nodes.len() {
        for i in 0..j {
            if depends(&strict[i], &strict[j]).is_none()
                || depends(&relaxed[i], &relaxed[j]).is_some()
            {
                continue;
            }
            let mut pairs = Vec::new();
            for (a, ka) in strict[i].effects.iter().zip(&keys[i]) {
                for (b, kb) in strict[j].effects.iter().zip(&keys[j]) {
                    if conflict(a, b).is_none() {
                        continue;
                    }
                    let ((ka, ha), (kb, hb)) = (ka.clone()?, kb.clone()?);
                    // A path against a URL, say: nothing to compare them by.
                    if ha != hb {
                        return None;
                    }
                    pairs.push((ka, kb, ha));
                }
            }
            dropped.push((i, j, pairs));
        }
    }
    if dropped.is_empty() {
        return None;
    }
    let relaxed_plan = plan(&relaxed);
    let strict = plan(strict);
    if relaxed_plan.levels.len() >= strict.levels.len()
        && relaxed_plan.chains.len() <= strict.chains.len()
    {
        return None;
    }
    let mut chain_of = vec![0; nodes.len()];
    for (c, members) in relaxed_plan.chains.iter().enumerate() {
        for &v in members {
            chain_of[v] = c;
        }
    }
    let mut level_of = vec![0; relaxed_plan.chains.len()];
    for (l, chains) in relaxed_plan.levels.iter().enumerate() {
        for &c in chains {
            level_of[c] = l;
        }
    }
    // A chain waits for one of its own level: an earlier level has ended before it starts, and a
    // later one would never start.
    let mut conds: HashMap<(usize, usize), Pairs> = HashMap::new();
    for (i, j, pairs) in dropped {
        let (x, y) = (chain_of[i], chain_of[j]);
        if x == y || level_of[x] < level_of[y] {
            continue;
        }
        // A gate runs from the chain that starts first, so gates cannot wait in a circle. It
        // also runs from a chain listed earlier in the level: in synchronous code, the level's
        // jobs start in that order, and jobs the thread pool has no room for run on the calling
        // thread in that order, so a job only ever waits for one that has started or finished.
        let index = |c: usize| {
            relaxed_plan.levels[level_of[c]]
                .iter()
                .position(|&d| d == c)
        };
        if level_of[x] > level_of[y]
            || relaxed_plan.chains[x][0] > relaxed_plan.chains[y][0]
            || index(x) > index(y)
        {
            return None;
        }
        conds.entry((x, y)).or_default().extend(pairs);
    }
    let mut gates = Vec::new();
    let mut prelude: Vec<Stmt> = Vec::new();
    let mut paths = false;
    let mut conds: Vec<_> = conds.into_iter().collect();
    conds.sort_by_key(|(k, _)| *k);
    for ((on, waits), pairs) in conds {
        // A dependency dropped with nothing to compare would run unordered: keep the strict plan.
        let compared = Compared::new(pairs)?;
        *ids += 1;
        let cond = format_ident!("__psync_overlap{}", *ids);
        paths |= !compare.owned_files && compared.iter().any(|(_, _, h)| *h == How::Path);
        let (gate, stmt) = Gate::new(on, waits, cond, &compared, compare);
        prelude.push(stmt);
        gates.push(gate);
    }
    if !paths {
        return Some((relaxed_plan, gates, prelude));
    }
    // Paths overlap when one is the other or a directory that contains it, after lexical
    // normalization.
    let helper: Stmt = syn::parse_quote! {
        #[allow(unused)]
        let __psync_overlap = |a: &dyn ::core::convert::AsRef<::std::path::Path>,
                               b: &dyn ::core::convert::AsRef<::std::path::Path>| {
            let norm = |p: &dyn ::core::convert::AsRef<::std::path::Path>| -> ::std::path::PathBuf {
                p.as_ref()
                    .components()
                    .filter(|c| !::core::matches!(c, ::std::path::Component::CurDir))
                    .collect()
            };
            let (a, b) = (norm(a), norm(b));
            a.starts_with(&b) || b.starts_with(&a)
        };
    };
    prelude.insert(0, helper);
    Some((relaxed_plan, gates, prelude))
}
