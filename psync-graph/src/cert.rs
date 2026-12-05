//! Certificates of `#[psync::graph]` schedules, for `psync-cert` and `cargo psync cert`.
//!
//! [`certify`] writes, for each region psync makes concurrent and `cargo psync check` validated,
//! a certificate as a Lean module that `verify/Cert.lean`'s checker decides (see the `psync-cert`
//! binary for the format). It also gives each rewritten region and prefetched loop a row
//! ([`Row`]): whether the region is *certified* (P1), or why not. A region is certified only if
//! it is validated (P5), every call in it is decided by the compiler's facts, a declared spec or
//! a shipped rule, never a guess ([`crate::RegionReport::guessed`]), and its premises are printed
//! in its certificate. A prefetched loop is not in the modelled language yet (P3). A crate never
//! gets one "safe" bit: each region has its own verdict.
use crate::facts::{FactTable, use_facts};
use crate::{CertNode, Options, Report, transform_fn};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use syn::{ItemFn, visit::Visit};

/// What to certify.
#[derive(Clone, Debug, Default)]
pub struct Input {
    /// The source files to read `#[psync::graph]` functions from.
    pub files: Vec<String>,
    /// `facts.tsv` text, from `cargo psync check` (empty: none).
    pub facts: String,
    /// `validated.tsv` text, from `cargo psync check`.
    pub validated: String,
    /// Files whose unsafe schedules are planted on purpose (`check cN = false` is expected).
    pub expect_unsafe: Vec<String>,
    /// The premise line on plan = run, for each certificate's comment.
    pub plan_run: String,
}

/// The premise line on plan = run for this repository's own suites (`scripts/plan-run.sh`).
pub const PLAN_RUN_REPO: &str = "plan = run is tested, not proved: `scripts/plan-run.sh` runs \
tests/graph.rs, tests/sync.rs, graph_suite and the driver fixture with psync's `trace` feature, and \
each run of this region to its end must be this plan; rustc is trusted (P16) for every run the \
tests do not make.";

/// The premise line on plan = run for any other crate.
pub const PLAN_RUN_UNTESTED: &str = "plan = run is not tested for this crate (psync's `trace` \
feature and a run of the region would test it): the compiled code's structure is validated against \
the plan (P5), and rustc is trusted (P16) to run it as compiled.";

/// The premise of a certificate in which the compiler's facts read an HTTP request.
pub const HTTP_SAFE_PREMISE: &str = "RFC 9110, trusted and not checked: a request built with a \
literal safe method (`http::Request::get`, `head`, `options`, `trace`) does not change the server, \
so such requests are reads of `HTTP`; every other method, and a method set by `.method(..)`, is an \
ordered write";

/// The premise of a certificate in which the compiler's facts read the `log` facade's logger.
pub const LOG_PREMISE: &str = "the `log` facade, trusted and not checked: the program's logger's \
`Log::enabled` only reads its settings, and `Log::log` and `Log::flush` write the output in order";

/// The premise of a certificate whose facts used a library's summary: library mode leaves out a
/// published crate's internal state, `dyn` calls and panics. `crates` names them.
pub fn library_premise(crates: &[String]) -> String {
    let list = crates.join(", ");
    format!(
        "library opacity, trusted and not checked: inside {list} and the libraries they call, \
         internal state (statics, runtime contexts, caches), `dyn` calls, calls through function \
         pointers and panics do not change what the program computes (library-opaque({list}))"
    )
}

/// The function's own declarations that decide calls, trusted and not checked: `effects(..)` and
/// `calls = ..`. `None` when it declares none.
fn declared_premise(c: &crate::effects::Config) -> Option<String> {
    let mut parts = Vec::new();
    for (kind, names) in [
        ("read", &c.reads),
        ("write", &c.writes),
        ("ordered", &c.ordered),
    ] {
        if !names.is_empty() {
            parts.push(format!("{kind}({})", names.join(", ")));
        }
    }
    let effects = (!parts.is_empty()).then(|| format!("`effects({})`", parts.join(", ")));
    let calls = c.calls.map(|k| {
        format!(
            "`calls = {}`",
            match k {
                crate::effects::Calls::Read => "read",
                crate::effects::Calls::Write => "write",
                crate::effects::Calls::WriteIndependent => "write_independent",
                crate::effects::Calls::Independent => "independent",
            }
        )
    });
    let declared: Vec<String> = effects.into_iter().chain(calls).collect();
    (!declared.is_empty()).then(|| {
        format!(
            "declared by the function, trusted and not checked: {}; the calls these decide have \
             the effects declared",
            declared.join(" and ")
        )
    })
}

/// Why a prefetched loop is not certified, the first qualification it misses: validated (P5),
/// no guessed call, and a loop certificate (P3, not generated yet).
fn loop_unqualified(l: &crate::LoopReport, guessed: &[(usize, String)], validated: bool) -> String {
    if !validated {
        return format!(
            "a prefetched loop, not validated: no record that its compiled code runs the plan `{}` (P5)",
            l.plan
        );
    }
    if !guessed.is_empty() {
        let calls: Vec<String> = guessed
            .iter()
            .map(|(line, c)| format!("{c} (line {line})"))
            .collect();
        return format!("a prefetched loop, guessed: {}", calls.join(", "));
    }
    "a prefetched loop, validated (P5): its loop certificate is not generated yet (P3)".into()
}

/// `LoopCert.lean`'s `overlapAcross`: two places of different items. `$item` against `$item` at
/// the same position never meets (P3a); against anything else it may, as a hole does.
fn overlap_across(holes: &BTreeSet<usize>, item: usize, a: &[usize], b: &[usize]) -> bool {
    for (&x, &y) in a.iter().zip(b) {
        if x == item && y == item {
            return false;
        }
        if x != y {
            return holes.contains(&x) || holes.contains(&y) || x == item || y == item;
        }
    }
    true
}

/// `LoopCert.lean`'s `indAcross`: block `a` of one item and block `b` of another are independent.
fn ind_across(holes: &BTreeSet<usize>, item: usize, a: &Ids, b: &Ids) -> bool {
    let any = |xs: &[Vec<usize>], ys: &[Vec<usize>]| {
        xs.iter()
            .any(|p| ys.iter().any(|q| overlap_across(holes, item, p, q)))
    };
    let b_all: Vec<Vec<usize>> = b.reads.iter().chain(&b.writes).cloned().collect();
    !any(&a.writes, &b_all) && !any(&b.writes, &a.reads)
}

/// Write a prefetched loop's certificate (`def <id> : PsyncLoop.LoopCert`) and the theorem that
/// `checkLoop` decides on it, and return its verdict: safe when accepted; when rejected, unsafe
/// for a loop planted to be (`--expect-unsafe`), otherwise not certified, with the failing check.
#[allow(clippy::too_many_arguments)]
fn emit_loop(
    out: &mut String,
    interner: &mut Interner,
    id: &str,
    title: &str,
    l: &crate::LoopReport,
    cert: &crate::LoopCertNodes,
    plan_run: &str,
    planted: bool,
) -> Verdict {
    let node = |interner: &mut Interner, n: &crate::CertNode| -> (String, Ids) {
        let text = format!(
            "{{ reads := {}, writes := {} }}",
            interner.places(&n.reads),
            interner.places(&n.writes)
        );
        let ids = Ids {
            reads: n.reads.iter().map(|p| interner.ids(p)).collect(),
            writes: n.writes.iter().map(|p| interner.ids(p)).collect(),
        };
        (text, ids)
    };
    let item = interner.ids(&["$item".to_string()])[0];
    // State measured on purpose (`observed`) is hidden, as in a region's certificate: its order
    // is not kept. The certificate is written without it, and the hidden places are listed.
    let observed: Vec<Vec<String>> = [&cert.pre, &cert.rest, &cert.carried]
        .iter()
        .flat_map(|n| &n.observed)
        .fold(Vec::new(), |mut v, p| {
            if !v.contains(p) {
                v.push(p.clone());
            }
            v
        });
    let (pre_text, pre) = node(interner, &cert.pre);
    let (rest_text, rest) = node(interner, &cert.rest);
    let (carried_text, carried) = node(interner, &cert.carried);
    let observed_ids: Vec<Vec<usize>> = observed.iter().map(|p| interner.ids(p)).collect();
    let own: Vec<Vec<usize>> = cert.own.iter().map(|p| interner.ids(p)).collect();
    let dead: Vec<Vec<usize>> = cert.dead.iter().map(|p| interner.ids(p)).collect();
    let own_text = interner.places(&cert.own);
    let dead_text = interner.places(&cert.dead);
    let holes = interner.1.clone();
    // `checkLoop`, as `LoopCert.lean` decides it.
    let ind = |a: &Ids, b: &Ids| ind_across(&holes, item, a, b);
    let covered = |w: &Vec<usize>, by: &[&Vec<usize>]| by.iter().any(|o| w.starts_with(o));
    let own_refs: Vec<&Vec<usize>> = own.iter().collect();
    let own_dead: Vec<&Vec<usize>> = own.iter().chain(&dead).collect();
    // `LoopCert.hiding`: the blocks without the places under an observed place.
    // Rests on threads (`… streamed par`): `checkParRests` adds `rr`, the rests of two items.
    let par = l.plan.ends_with(" streamed par");
    let checker = if par { "checkParRests" } else { "checkLoop" };
    let failing_of = |pre: &Ids, rest: &Ids, carried: &Ids| -> Vec<&'static str> {
        let mut checks = vec![
            ("pp", cert.independent || ind(pre, pre)),
            ("rp", cert.independent || ind(rest, pre)),
            ("pc", ind(pre, carried)),
            ("rc", ind(rest, carried)),
            (
                "deadOK",
                (!cert.exits || cert.speculate || pre.writes.iter().all(|w| covered(w, &own_refs)))
                    && (!cert.carried_exits
                        || cert.speculate
                        || carried.writes.iter().all(|w| covered(w, &own_dead))),
            ),
        ];
        if par {
            checks.push(("rr", ind(rest, rest)));
        }
        checks
            .iter()
            .filter(|(_, ok)| !ok)
            .map(|(n, _)| *n)
            .collect()
    };
    let strict = failing_of(&pre, &rest, &carried);
    let failing = failing_of(
        &hide(&pre, &observed_ids),
        &hide(&rest, &observed_ids),
        &hide(&carried, &observed_ids),
    );
    let mut premises = format!(
        "Validated (P5): `cargo psync check` found the compiled code running the loop plan `{}`: \
each item's prefix runs its statements in order in the body the bounded join runs, the join comes \
before the rest, and each recorded exit is replayed before its item's rest. Premises, not read from \
the compiled code: the join's futures are that body applied to each item in order, and the rest runs \
as written after its marker.\n\nEvery call's effect is decided by the compiler's facts, a declared \
spec or a shipped rule, never a guess. So a statement's effects are its places, and statements \
are not also kept in order as effects (`e`), except one that invokes a macro (its body is not read).\n",
        l.plan
    );
    if cert.item_targets {
        premises.push_str(&match l.check.as_str() {
            "checked at run time" => {
                "\nDistinct items (P3a): the targets marked as the item's own \
are compared at run time, and the loop runs as written when two items share one.\n"
                    .to_string()
            }
            why => format!(
                "\nRelies on P3a, distinct items: two items' targets marked as the item's own are \
different objects{}. A name bound in the loop counts as the item's own, also when it is computed \
from state carried across items.\n",
                why.strip_prefix("assumed distinct")
                    .map(|w| format!(" (not checked at run time{w})"))
                    .unwrap_or_default()
            ),
        });
    }
    if !observed.is_empty() && !strict.is_empty() {
        let shown: Vec<String> = observed
            .iter()
            .map(|p| format!("`{}`", p.join("/")))
            .collect();
        premises.push_str(&format!(
            "\nSafe but for observed state: the places of state measured on purpose ({}) are hidden \
(`{id}_observed`), so their order across items is not kept.\n",
            shown.join(", ")
        ));
    }
    if cert.fission {
        premises.push_str(
            "\nFission: the macro split the loop, and each item's carried part runs for every item \
first, as a plain loop whose exits are replayed at their item's turn. That loop is taken as written \
by the macro; P5 validates the prefetched loop after it, not this one.\n",
        );
    }
    if cert.independent {
        premises.push_str(
            "\nRelies on `#[psync::independent]` (P9): the items are taken not to interfere, which \
waives the checks across items' prefixes and rests (`pp`, `rp`).\n",
        );
    }
    if cert.speculate {
        premises.push_str(
            "\n`#[psync::speculate]`: running later items' prefixes past an exit is harmless.\n",
        );
    }
    // For a loop, a run to its end is this: every started item's prefix ran its statements in
    // order, in that item's own job; then each item had its turn, in order, and its rest started
    // only after its whole prefix.
    premises.push_str(&format!(
        "\n{}\n",
        plan_run.replace(
            "each run of this region to its end must be this plan",
            "each run of this loop to its end must be this plan (each started item's prefix runs its \
statements in order in that item's own job, and each item's turn comes in order, its rest only \
after its whole prefix)"
        )
        .replace("a run of the region", "a run of the loop")
    ));
    let mut fields = format!(
        "  pre := {pre_text}\n  rest := {rest_text}\n  item := {item}\n  own := {own_text}\n"
    );
    if !carried.reads.is_empty() || !carried.writes.is_empty() {
        fields.push_str(&format!("  carried := {carried_text}\n"));
    }
    if !holes.is_empty() {
        let ids: Vec<String> = holes.iter().map(usize::to_string).collect();
        fields.push_str(&format!("  holes := [{}]\n", ids.join(", ")));
    }
    for (flag, on) in [
        ("exits", cert.exits),
        ("speculate", cert.speculate),
        ("carriedExits", cert.carried_exits),
        ("independent", cert.independent),
    ] {
        if on {
            fields.push_str(&format!("  {flag} := true\n"));
        }
    }
    if !cert.dead.is_empty() {
        fields.push_str(&format!("  dead := {dead_text}\n"));
    }
    // The same certificate covers both orders: `LoopRegion.agree` (every prefix first) and
    // `LoopRegion.agree_streamed` (each rest once its own prefix has finished).
    let streamed = if l.plan.ends_with(" streamed par") {
        "Its rests are streamed and the ready ones run together on threads: \
         `ParLoopRegion.agree_par` (`ParRests.lean`) gives the meaning of this certificate for \
         that order, with `rr`, the rests of two items, checked too.\n\n"
    } else if l.plan.ends_with(" streamed") {
        "Its rests are streamed: `LoopRegion.agree_streamed` (`StreamRegion.lean`) gives the \
         meaning of this certificate for that order.\n\n"
    } else {
        ""
    };
    let _ = write!(
        out,
        "\n/-- {title}\n\n{premises}{streamed}-/\ndef {id} : PsyncLoop.LoopCert where\n{fields}"
    );
    // As for a region: the observed places stay in the blocks, and the certificate is checked
    // with them hidden, and also shown to matter (`_strict`) when they do.
    let target = if observed.is_empty() || strict.is_empty() {
        id.to_string()
    } else {
        let _ = write!(
            out,
            "\n/-- The places of `{id}` that hold state measured on purpose. -/\n\
             def {id}_observed : List Place := {}\n",
            interner.places(&observed)
        );
        format!("({id}.hiding {id}_observed)")
    };
    if strict.is_empty() {
        let _ = write!(
            out,
            "\n/-- $$\\mathrm{{{checker}}}(\\mathtt{{{id}}}) = \\mathsf{{true}}$$ -/\n\
             theorem {id}_ok : PsyncLoop.{checker} {id} = true := by decide\n"
        );
        Verdict::Safe
    } else if failing.is_empty() {
        let _ = write!(
            out,
            "\n/-- $$\\mathrm{{{checker}}}(\\mathrm{{hiding}}(\\mathtt{{{id}}})) = \\mathsf{{true}}$$ -/\n\
             theorem {id}_ok : PsyncLoop.{checker} {target} = true := by decide\n\n\
             /-- With the observed state counted, the loop is rejected ({}): the order across items \
             changes that state as sequential code would not. -/\n\
             theorem {id}_strict : PsyncLoop.{checker} {id} = false := by decide\n",
            strict.join(", ")
        );
        Verdict::SafeButObserved
    } else {
        let _ = write!(
            out,
            "\n/-- Rejected: {} fail{}. -/\n\
             theorem {id}_rejected : PsyncLoop.{checker} {target} = false := by decide\n",
            failing.join(", "),
            if failing.len() == 1 { "s" } else { "" }
        );
        if planted {
            Verdict::Unsafe
        } else {
            Verdict::NotCertified(format!(
                "a prefetched loop whose certificate is rejected: {} (P3)",
                failing.join(", ")
            ))
        }
    }
}

/// One region's (or prefetched loop's) verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// `check cN = true`.
    Safe,
    /// `check (cN.hiding cN_observed) = true`: safe but for state measured on purpose.
    SafeButObserved,
    /// `check cN = false`: the schedule is unsafe with the places found.
    Unsafe,
    /// Not certified, and why.
    NotCertified(String),
}

/// A row of the report.
#[derive(Clone, Debug)]
pub struct Row {
    /// The source file.
    pub file: String,
    /// The function the region or loop is in.
    pub function: String,
    /// `region N`, or `loop at line L`.
    pub what: String,
    /// The certificate's name in the Lean module, if one was written.
    pub id: Option<String>,
    /// What the certificate says.
    pub verdict: Verdict,
    /// Whether the verdict rests on more than the compiler's facts: on what the function declares
    /// (`effects(..)`, `calls = ..`) or on a shipped premise (RFC 9110, the `log` facade), each
    /// trusted and not checked.
    pub declared: bool,
    /// The library crates whose opacity the verdict rests on ([`library_premise`]), sorted.
    pub opaque_libraries: Vec<String>,
}

impl Row {
    /// Certified (P1): safe, or safe but for observed state, and qualified.
    pub fn certified(&self) -> bool {
        matches!(self.verdict, Verdict::Safe | Verdict::SafeButObserved)
    }
}

/// What [`certify`] produced.
#[derive(Clone, Debug, Default)]
pub struct Output {
    /// The Lean module.
    pub lean: String,
    /// Each certificate's function and its statements' source lines (`psync-cert --index`).
    pub index: Vec<serde_json::Value>,
    /// One row per region and loop, for `verify/certified.tsv`.
    pub rows: Vec<Row>,
    /// One line: the counts.
    pub summary: String,
    /// A function could not be read, a region was not validated, or a schedule not expected to
    /// be unsafe is.
    pub failed: bool,
}

#[derive(Default)]
struct Collect(Vec<ItemFn>);

fn is_graph(attrs: &[syn::Attribute]) -> bool {
    attrs
        .iter()
        .any(|a| a.path().segments.last().is_some_and(|s| s.ident == "graph"))
}

/// `graph_suite`'s `example! { .., options: (..), .., async fn .. }`: the function, with the
/// attribute the macro puts on it, `#[psync::graph(options)]`.
fn from_example(tokens: proc_macro2::TokenStream) -> Option<ItemFn> {
    use proc_macro2::TokenTree;
    let tts: Vec<TokenTree> = tokens.into_iter().collect();
    let mut options = proc_macro2::TokenStream::new();
    for w in tts.windows(3) {
        if let (TokenTree::Ident(i), TokenTree::Punct(p), TokenTree::Group(g)) =
            (&w[0], &w[1], &w[2])
            && i == "options"
            && p.as_char() == ':'
        {
            options = g.stream();
        }
    }
    let start = tts.windows(2).position(|w| {
        matches!((&w[0], &w[1]), (TokenTree::Ident(a), TokenTree::Ident(f)) if a == "async" && f == "fn")
    })?;
    let function: proc_macro2::TokenStream = tts[start..].iter().cloned().collect();
    syn::parse2(quote::quote!(#[psync::graph(#options)] #function)).ok()
}

impl<'ast> Visit<'ast> for Collect {
    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        if m.path.segments.last().is_some_and(|s| s.ident == "example")
            && let Some(f) = from_example(m.tokens.clone())
        {
            self.0.push(f);
        }
    }
    fn visit_item_fn(&mut self, f: &'ast ItemFn) {
        if is_graph(&f.attrs) {
            self.0.push(f.clone());
        }
        syn::visit::visit_item_fn(self, f);
    }
    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        if is_graph(&f.attrs) {
            self.0.push(ItemFn {
                attrs: f.attrs.clone(),
                vis: f.vis.clone(),
                sig: f.sig.clone(),
                block: Box::new(f.block.clone()),
            });
        }
        syn::visit::visit_impl_item_fn(self, f);
    }
}

fn options(f: &ItemFn) -> Result<Options, syn::Error> {
    match f
        .attrs
        .iter()
        .find(|a| a.path().segments.last().is_some_and(|s| s.ident == "graph"))
        .map(|a| &a.meta)
    {
        Some(syn::Meta::List(l)) => Options::parse(l.tokens.clone()),
        _ => Ok(Options::default()),
    }
}

/// Segments to numbers; holes (`$hole:..`, a `format!` placeholder) are recorded per certificate.
struct Interner(HashMap<String, usize>, std::collections::BTreeSet<usize>);

impl Interner {
    fn place(&mut self, p: &[String]) -> String {
        let ids: Vec<String> = p
            .iter()
            .map(|s| {
                let n = self.0.len();
                let id = *self.0.entry(s.clone()).or_insert(n);
                if s.starts_with("$hole:") {
                    self.1.insert(id);
                }
                id.to_string()
            })
            .collect();
        format!("[{}]", ids.join(", "))
    }
    fn ids(&mut self, p: &[String]) -> Vec<usize> {
        p.iter()
            .map(|s| {
                let n = self.0.len();
                let id = *self.0.entry(s.clone()).or_insert(n);
                if s.starts_with("$hole:") {
                    self.1.insert(id);
                }
                id
            })
            .collect()
    }
    fn places(&mut self, ps: &[Vec<String>]) -> String {
        let items: Vec<String> = ps.iter().map(|p| self.place(p)).collect();
        format!("[{}]", items.join(", "))
    }
}

/// A certificate's node with interned places.
#[derive(Clone, Default)]
struct Ids {
    reads: Vec<Vec<usize>>,
    writes: Vec<Vec<usize>>,
}

/// `Cert.lean`'s `overlap`: agree until one ends, or first differ where either has a hole.
fn overlap(holes: &BTreeSet<usize>, a: &[usize], b: &[usize]) -> bool {
    for (x, y) in a.iter().zip(b) {
        if x != y {
            return holes.contains(x) || holes.contains(y);
        }
    }
    true
}

/// Whether two places overlap, as the checker decides (`overlap`), for tests of the place model.
#[cfg(test)]
pub(crate) fn places_overlap(a: &[String], b: &[String]) -> bool {
    let mut interner = Interner(HashMap::new(), BTreeSet::new());
    let (a, b) = (interner.ids(a), interner.ids(b));
    overlap(&interner.1, &a, &b)
}

fn any_overlap(
    holes: &BTreeSet<usize>,
    xs: &[Vec<usize>],
    ys: &[Vec<usize>],
) -> Option<(usize, usize)> {
    for (i, p) in xs.iter().enumerate() {
        for (j, q) in ys.iter().enumerate() {
            if overlap(holes, p, q) {
                return Some((i, j));
            }
        }
    }
    None
}

fn indep(holes: &BTreeSet<usize>, a: &Ids, b: &Ids) -> bool {
    let b_all: Vec<Vec<usize>> = b.reads.iter().chain(&b.writes).cloned().collect();
    any_overlap(holes, &a.writes, &b_all).is_none()
        && any_overlap(holes, &b.writes, &a.reads).is_none()
}

/// `Cert.lean`'s `check`, and the first pair of nodes it trips on.
fn check(
    holes: &BTreeSet<usize>,
    nodes: &[Ids],
    levels: &[Vec<Vec<usize>>],
) -> Result<(), (usize, usize)> {
    let ind = |i: usize, j: usize| indep(holes, &nodes[i], &nodes[j]);
    for level in levels {
        for (a, ch) in level.iter().enumerate() {
            for ch2 in &level[a + 1..] {
                for &x in ch {
                    for &y in ch2 {
                        if !ind(x, y) {
                            return Err((x, y));
                        }
                    }
                }
            }
        }
    }
    let mut rest: Vec<usize> = levels.iter().flatten().flatten().copied().collect();
    for x in 0..nodes.len() {
        let Some(at) = rest.iter().position(|&y| y == x) else {
            return Err((x, x));
        };
        if let Some(&y) = rest[..at].iter().find(|&&y| !ind(y, x)) {
            return Err((y, x));
        }
        rest.remove(at);
    }
    if rest.is_empty() {
        Ok(())
    } else {
        Err((rest[0], rest[0]))
    }
}

/// `Cert.hiding`: the node without the places under an observed place.
fn hide(n: &Ids, observed: &[Vec<usize>]) -> Ids {
    let keep = |p: &Vec<usize>| !observed.iter().any(|o| p.starts_with(o));
    Ids {
        reads: n.reads.iter().filter(|p| keep(p)).cloned().collect(),
        writes: n.writes.iter().filter(|p| keep(p)).cloned().collect(),
    }
}

/// A place the macro compares at run time (a gate): its target is a run-time path or key.
fn gated(p: &[String]) -> bool {
    p.concat().contains(" (compared at run time)")
}

/// The facts pass's node with every file the build cannot compare cut back to `w/fs`, any
/// file. Differently spelled paths may name one file (a link, `..`), and only a gate compares
/// files at run time: the macro gates the file calls it sees in the statement (also in the
/// build, from the tokens), not the files a callee names out of its sight. So a file place from
/// the facts that is neither gated nor the tokens' own overlaps every file. Under the premise
/// `files = "distinct"` it keeps its spelling (`union` without the cut).
fn cut_files(tokens: &CertNode, facts: &CertNode) -> CertNode {
    let has = |p: &Vec<String>| tokens.reads.contains(p) || tokens.writes.contains(p);
    let cut = |ps: &[Vec<String>]| -> Vec<Vec<String>> {
        ps.iter()
            .map(|p| {
                if p.len() > 2 && p[..2] == ["w", "fs"] && !gated(p) && !has(p) {
                    p[..2].to_vec()
                } else {
                    p.clone()
                }
            })
            .collect()
    };
    CertNode {
        reads: cut(&facts.reads),
        writes: cut(&facts.writes),
        observed: facts.observed.clone(),
    }
}

/// The facts pass's node under the premise `files = "distinct"`: each file place widened to any
/// file (a callee's own path, which no gate can key) takes its spelling from the pass with
/// `path_text` (`spelled`); gated and spelled places stay.
fn premise(tokens: &CertNode, facts: &CertNode, spelled: &CertNode) -> CertNode {
    let any = vec!["w".to_string(), "fs".to_string()];
    let has = |p: &Vec<String>| tokens.reads.contains(p) || tokens.writes.contains(p);
    let spell = |ps: &[Vec<String>], text: &[Vec<String>]| -> Vec<Vec<String>> {
        if !ps.iter().any(|p| *p == any && !has(p)) {
            return ps.to_vec();
        }
        let mut out: Vec<Vec<String>> = ps.iter().filter(|p| **p != any).cloned().collect();
        for p in text {
            if p.len() > 2 && p[..2] == any[..] && !gated(p) && !out.contains(p) {
                out.push(p.clone());
            }
        }
        out
    };
    CertNode {
        reads: spell(&facts.reads, &spelled.reads),
        writes: spell(&facts.writes, &spelled.writes),
        observed: facts.observed.clone(),
    }
}

/// Every place of `a`, and those of `b` it lacks.
fn union(a: &CertNode, b: &CertNode) -> CertNode {
    let mut out = a.clone();
    for (to, from) in [
        (&mut out.reads, &b.reads),
        (&mut out.writes, &b.writes),
        (&mut out.observed, &b.observed),
    ] {
        for p in from {
            if !to.contains(p) {
                to.push(p.clone());
            }
        }
    }
    out
}

/// What a certificate rests on besides Lean's check, for its doc comment. The schedule was
/// checked against the compiled code (P5); exits, panics and `speculate` were not, and are
/// listed as taken from the tokens and the compiler's facts.
fn premises(region: &crate::RegionReport, cert: &[CertNode], plan_run: &str) -> String {
    let list = |nodes: Vec<usize>| -> String {
        if nodes.is_empty() {
            "none".into()
        } else {
            nodes
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        }
    };
    let exit_place = |j: usize| vec!["x".to_string(), j.to_string()];
    let exits: Vec<usize> = (0..cert.len())
        .filter(|&j| region.nodes.get(j).is_some_and(|n| n.exits))
        .collect();
    let panics: Vec<usize> = (0..cert.len())
        .filter(|&j| cert[j].writes.contains(&exit_place(j)) && !exits.contains(&j))
        .collect();
    let speculate: Vec<usize> = (0..cert.len())
        .filter(|&j| region.nodes.get(j).is_some_and(|n| n.speculate))
        .collect();
    format!(
        "Validated (P5): `cargo psync check` found the compiled code running the plan `{}: its \
         levels, chains, statement order and gates; and for each chain run in a join, whether and \
         where it can end the function early, from where the compiled code replays its exits. \
         Nodes that may end the function early (`?`, `return`, `break`): {}.\n\n\
         Premises, taken from the tokens and the compiler's facts, not read from the compiled code:\n\
         - other nodes that may panic (`unwrap`, `panic!`, or a callee the compiler's facts say panics): {};\n\
         - nodes whose writes may run ahead of earlier exits (`speculate`): {} (taken from marker);\n\
         - in a hoisted `if` or `match`, the order of its statements is the first occurrence of each \
         one's marker;\n\
         - {}\n",
        match region.plan.strip_suffix(" gates ") {
            Some(levels) => format!("{levels}` (no gates)"),
            None => format!("{}`", region.plan),
        },
        list(exits),
        list(panics),
        list(speculate),
        plan_run,
    )
}

/// Certify every `#[psync::graph]` function in `input.files`: the Lean module and one row per
/// rewritten region and prefetched loop. Messages about regions go to standard error.
pub fn certify(input: &Input) -> Output {
    let files = &input.files;
    let facts_text = &input.facts;
    let validated_text = &input.validated;
    let expect_unsafe = &input.expect_unsafe;
    let mut index: Vec<serde_json::Value> = Vec::new();
    let mut rows: Vec<Row> = Vec::new();
    // P5: the regions whose compiled code runs their plan, as planned from the tokens (what
    // `cargo build` compiles, and what is certified here): (file, function, plan).
    let canonical = |p: &str| {
        std::fs::canonicalize(p).map_or_else(|_| p.to_string(), |c| c.display().to_string())
    };
    let validated: std::collections::HashSet<(String, String, String)> = validated_text
        .lines()
        .filter_map(|line| {
            let mut cols = line.split('\t');
            let (file, function, plan, how) =
                (cols.next()?, cols.next()?, cols.next()?, cols.next()?);
            (how == "tokens").then(|| (canonical(file), function.to_string(), plan.to_string()))
        })
        .collect();
    let mut unvalidated = 0usize;
    let facts = (!facts_text.is_empty()).then(|| FactTable::parse(facts_text));
    let mut out = String::from(
        "import Cert\nimport LoopCert\n\n/-! Certificates generated by `psync-cert`; do not edit. -/\n\nnamespace PsyncCerts\nopen PsyncCert\n",
    );
    let mut interner = Interner(HashMap::new(), Default::default());
    let (mut count, mut failed) = (0usize, false);
    let mut loops = 0usize;
    let (mut proved, mut hidden, mut rejected) = (0usize, 0usize, 0usize);
    // Certificates also written under the premise `files = "distinct"`.
    let mut premised = 0usize;
    for file in files {
        let source = std::fs::read_to_string(file).expect("read file");
        let parsed = syn::parse_file(&source).expect("parse file");
        let mut collect = Collect::default();
        collect.visit_file(&parsed);
        let planted = expect_unsafe.iter().any(|p| file.starts_with(p.as_str()));
        let file_key = canonical(file);
        for function in collect.0 {
            let name = function.sig.ident.to_string();
            let opts = match options(&function) {
                Ok(o) => o,
                Err(e) => {
                    eprintln!("{file}: `{name}`: {e}");
                    failed = true;
                    continue;
                }
            };
            // What the function declares decides calls that nothing checks: a premise of every
            // certificate of the function.
            let declared = declared_premise(&opts.effects);
            // Shipped specs the compiler's facts used for a call of the function, trusted and not
            // checked: RFC 9110 for an HTTP request read as safe, the `log` facade's contract
            // for its logger.
            let lines = {
                use syn::spanned::Spanned;
                function.span().start().line..=function.span().end().line
            };
            let shipped: Vec<String> = [("HTTP", HTTP_SAFE_PREMISE), ("log", LOG_PREMISE)]
                .into_iter()
                .filter(|(domain, _)| {
                    facts.is_some_and(|t| t.reads_service(&file_key, lines.clone(), domain))
                })
                .map(|(_, premise)| premise.to_string())
                .collect();
            let declared = match (declared, shipped.is_empty()) {
                (d, true) => d,
                (d, false) => Some(
                    d.into_iter()
                        .chain(shipped)
                        .collect::<Vec<_>>()
                        .join(";\n- "),
                ),
            };
            // Library crates whose summaries decided calls of the function: their opacity is a
            // premise too, kept apart from `declared` so the row can say which it rests on.
            let opaque_libraries: Vec<String> = facts
                .map(|t| t.services_read(&file_key, lines.clone(), "library:"))
                .unwrap_or_default();
            let printed = match (&declared, opaque_libraries.is_empty()) {
                (d, true) => d.clone(),
                (d, false) => Some(
                    d.iter()
                        .cloned()
                        .chain([library_premise(&opaque_libraries)])
                        .collect::<Vec<_>>()
                        .join(";\n- "),
                ),
            };
            let region_plan_run = match &printed {
                Some(d) => format!("{d};\n- {}", input.plan_run),
                None => input.plan_run.clone(),
            };
            let loop_plan_run = match &printed {
                Some(d) => format!("{d}.\n\n{}", input.plan_run),
                None => input.plan_run.clone(),
            };
            // The schedule, from the tokens alone: what `cargo build` compiles.
            use_facts(None);
            let report: Report = transform_fn(&mut function.clone(), &opts);
            // The places, with the compiler's facts too.
            let with_facts: Option<Report> = facts.map(|t| {
                use_facts(Some((t, file.clone())));
                let r = transform_fn(&mut function.clone(), &opts);
                use_facts(None);
                r
            });
            // Paths as spellings, for the premise certificate's callee files.
            let spelled_facts: Option<Report> = facts.map(|t| {
                use_facts(Some((t, file.clone())));
                let mut o = opts.clone();
                o.owned_files = false;
                let r = transform_fn(&mut function.clone(), &o);
                use_facts(None);
                r
            });
            // A loop's places and guesses, as a region's, come from the expansion with the
            // compiler's facts when there are any: the loop there at the same line.
            for l in report.loops.iter().filter(|l| l.changed) {
                let line = l.prefetched_lines.first().map_or(0, |&(a, _)| a);
                let factual: Option<&crate::LoopReport> = with_facts
                    .as_ref()
                    .and_then(|w| w.loops.iter().find(|f| f.line == l.line));
                if let Some(f) = factual.filter(|f| !f.changed) {
                    rows.push(Row {
                        file: file.clone(),
                        function: name.clone(),
                        what: format!("loop at line {line}"),
                        id: None,
                        verdict: Verdict::NotCertified(format!(
                            "a prefetched loop that the compiler's facts would keep in order: {}",
                            f.reason
                        )),
                        declared: declared.is_some(),
                        opaque_libraries: opaque_libraries.clone(),
                    });
                    continue;
                }
                let guessed = factual.map_or(&l.guessed, |f| &f.guessed);
                let is_validated =
                    validated.contains(&(file_key.clone(), name.clone(), l.plan.clone()));
                let cert = match (&with_facts, factual) {
                    (Some(_), f) => f.and_then(|f| f.cert.as_ref()),
                    (None, _) => l.cert.as_ref(),
                };
                let (id, verdict) = match (is_validated && guessed.is_empty(), cert) {
                    (true, Some(_)) if facts.is_none() => (
                        None,
                        Verdict::NotCertified(
                            "a prefetched loop, without the compiler's facts: its calls' effects \
                             are not all decided"
                                .into(),
                        ),
                    ),
                    (true, Some(cert)) => {
                        loops += 1;
                        let id = format!("l{loops}");
                        index.push(serde_json::json!({
                            "id": id,
                            "file": file,
                            "function": name,
                            "loop": [l.line, l.end_line],
                            "prefix": l.prefetched_lines,
                            "prefix_cols": l.prefetched_cols,
                            "flattened": l.flattened,
                            "fission": cert.fission,
                        }));
                        let verdict = emit_loop(
                            &mut out,
                            &mut interner,
                            &id,
                            &format!("{file}: `{name}`, loop at line {line}"),
                            l,
                            cert,
                            &loop_plan_run,
                            planted,
                        );
                        (Some(id), verdict)
                    }
                    _ => (
                        None,
                        Verdict::NotCertified(loop_unqualified(l, guessed, is_validated)),
                    ),
                };
                rows.push(Row {
                    file: file.clone(),
                    function: name.clone(),
                    what: format!("loop at line {line}"),
                    id,
                    verdict,
                    declared: declared.is_some(),
                    opaque_libraries: opaque_libraries.clone(),
                });
            }
            for (r, region) in report.regions.iter().enumerate() {
                if !region.changed {
                    continue;
                }
                if !validated.contains(&(file_key.clone(), name.clone(), region.plan.clone())) {
                    eprintln!(
                        "{file}: `{name}`, region {r}: not validated, so no certificate: no record \
                         that its compiled code runs the plan `{}` (P5; run `cargo psync check`)",
                        region.plan
                    );
                    unvalidated += 1;
                    failed = true;
                    rows.push(Row {
                        file: file.clone(),
                        function: name.clone(),
                        what: format!("region {r}"),
                        id: None,
                        verdict: Verdict::NotCertified(format!(
                            "not validated: no record that its compiled code runs the plan `{}` (P5)",
                            region.plan
                        )),
                        declared: declared.is_some(),
                        opaque_libraries: opaque_libraries.clone(),
                    });
                    continue;
                }
                let id = format!("c{count}");
                interner.1.clear();
                count += 1;
                let factual = with_facts
                    .as_ref()
                    .and_then(|w| w.regions.get(r))
                    .filter(|w| w.cert.len() == region.cert.len());
                if with_facts.is_some() && factual.is_none() {
                    eprintln!(
                        "{file}: `{name}`, region {r}: the region has other statements with the compiler's facts"
                    );
                    failed = true;
                }
                let cert: Vec<CertNode> = match factual {
                    Some(w) => region
                        .cert
                        .iter()
                        .zip(&w.cert)
                        .map(|(a, b)| union(a, &cut_files(a, b)))
                        .collect(),
                    None => region.cert.clone(),
                };
                // Under the premise, where it says more than the default.
                let spelled = spelled_facts
                    .as_ref()
                    .and_then(|w| w.regions.get(r))
                    .filter(|w| w.cert.len() == region.cert.len());
                let distinct: Option<Vec<CertNode>> = factual
                    .map(|w| {
                        region
                            .cert
                            .iter()
                            .zip(&w.cert)
                            .enumerate()
                            .map(|(k, (a, b))| match spelled {
                                Some(t) => union(a, &premise(a, b, &t.cert[k])),
                                None => union(a, b),
                            })
                            .collect::<Vec<_>>()
                    })
                    .filter(|d| {
                        d.iter()
                            .zip(&cert)
                            .any(|(x, y)| x.reads != y.reads || x.writes != y.writes)
                    });
                let nodes: Vec<String> = cert
                    .iter()
                    .map(|n| {
                        format!(
                            "    {{ reads := {}, writes := {} }}",
                            interner.places(&n.reads),
                            interner.places(&n.writes)
                        )
                    })
                    .collect();
                let ids: Vec<Ids> = cert
                    .iter()
                    .map(|n| Ids {
                        reads: n.reads.iter().map(|p| interner.ids(p)).collect(),
                        writes: n.writes.iter().map(|p| interner.ids(p)).collect(),
                    })
                    .collect();
                let mut observed: Vec<Vec<String>> = Vec::new();
                for n in &cert {
                    for p in &n.observed {
                        if !observed.contains(p) {
                            observed.push(p.clone());
                        }
                    }
                }
                let observed_ids: Vec<Vec<usize>> =
                    observed.iter().map(|p| interner.ids(p)).collect();
                let distinct_nodes: Option<(Vec<String>, Vec<Ids>)> = distinct.as_ref().map(|d| {
                    let text = d
                        .iter()
                        .map(|n| {
                            format!(
                                "    {{ reads := {}, writes := {} }}",
                                interner.places(&n.reads),
                                interner.places(&n.writes)
                            )
                        })
                        .collect();
                    let ids = d
                        .iter()
                        .map(|n| Ids {
                            reads: n.reads.iter().map(|p| interner.ids(p)).collect(),
                            writes: n.writes.iter().map(|p| interner.ids(p)).collect(),
                        })
                        .collect();
                    (text, ids)
                });
                let levels_ids: Vec<Vec<Vec<usize>>> = region
                    .levels
                    .iter()
                    .map(|level| level.iter().map(|&c| region.chains[c].clone()).collect())
                    .collect();
                let levels: Vec<String> = levels_ids
                    .iter()
                    .map(|level| {
                        let chains: Vec<String> = level
                            .iter()
                            .map(|ch| {
                                let ns: Vec<String> = ch.iter().map(usize::to_string).collect();
                                format!("[{}]", ns.join(", "))
                            })
                            .collect();
                        format!("[{}]", chains.join(", "))
                    })
                    .collect();
                let holes = if interner.1.is_empty() {
                    String::new()
                } else {
                    let ids: Vec<String> = interner.1.iter().map(usize::to_string).collect();
                    format!("\n  holes := [{}]", ids.join(", "))
                };
                index.push(serde_json::json!({
                    "id": id,
                    "file": file,
                    "function": name,
                    "region": r,
                    "lines": region.nodes.iter().map(|n| [n.line, n.end_line]).collect::<Vec<_>>(),
                }));
                let strict = check(&interner.1, &ids, &levels_ids);
                let hidden_ids: Vec<Ids> = ids.iter().map(|n| hide(n, &observed_ids)).collect();
                let visible = check(&interner.1, &hidden_ids, &levels_ids);
                let (n, depth) = (nodes.len(), levels.len());
                let _ = write!(
                    out,
                    "\n/-- {file}: `{name}`, region {r}\n\n{}-/\ndef {id} : Cert where\n  nodes := [\n{}]\n  levels := [{}]{holes}\n",
                    premises(region, &cert, &region_plan_run),
                    nodes.join(",\n"),
                    levels.join(", ")
                );
                let why = |(i, j): (usize, usize)| -> String {
                    let names = |ps: &[Vec<String>]| -> String {
                        ps.iter()
                            .map(|p| p.join("/"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    format!(
                        "n{i} (writes {}; reads {}) and n{j} (writes {}; reads {})",
                        names(&cert[i].writes),
                        names(&cert[i].reads),
                        names(&cert[j].writes),
                        names(&cert[j].reads)
                    )
                };
                // P1: certified only if every call is decided by a fact, a spec or a shipped rule.
                let mut unqualified: Vec<String> = Vec::new();
                match (&with_facts, factual) {
                    (None, _) => unqualified
                        .push("no compiler facts: its calls are judged by their names".into()),
                    (Some(_), None) => {
                        unqualified.push("its statements differ with the compiler's facts".into())
                    }
                    (Some(_), Some(w)) if !w.guessed.is_empty() => unqualified.push(format!(
                        "guessed: {}",
                        w.guessed
                            .iter()
                            .map(|(l, c)| format!("{c} (line {l})"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )),
                    _ => {}
                }
                let verdict = if !unqualified.is_empty() {
                    Verdict::NotCertified(unqualified.join("; "))
                } else {
                    match (&strict, &visible) {
                        (Ok(()), _) => Verdict::Safe,
                        (Err(_), Ok(())) => Verdict::SafeButObserved,
                        _ => Verdict::Unsafe,
                    }
                };
                rows.push(Row {
                    file: file.clone(),
                    function: name.clone(),
                    what: format!("region {r}"),
                    id: Some(id.clone()),
                    verdict,
                    declared: declared.is_some(),
                    opaque_libraries: opaque_libraries.clone(),
                });
                match (strict, visible) {
                    (Ok(()), _) => {
                        proved += 1;
                        let _ = write!(
                            out,
                            "\n/-- $$\\operatorname{{check}}(\\mathtt{{{id}}}) = \\mathsf{{true}}$$\n\n\
                             The schedule psync generated for `{name}` ({file}, region {r}): {n} statements in {depth} \
                             level(s). By `PsyncCert.check_sound`, every concurrent execution of it equals running \
                             the {n} statements in program order. -/\n\
                             theorem {id}_ok : check {id} = true := by decide\n"
                        );
                    }
                    (Err(_), Ok(())) => {
                        hidden += 1;
                        let obs: Vec<String> = observed.iter().map(|p| p.join("/")).collect();
                        let _ = write!(
                            out,
                            "\n/-- The places of `{id}` that hold state measured on purpose: {}. -/\n\
                             def {id}_observed : List Place := {}\n\n\
                             /-- $$\\operatorname{{check}}(\\mathrm{{hiding}}(\\mathtt{{{id}}})) = \\mathsf{{true}}$$\n\n\
                             The schedule psync generated for `{name}` ({file}, region {r}): {n} statements in {depth} \
                             level(s). Every concurrent execution of it equals running the {n} statements in program \
                             order, on everything but the observed state. -/\n\
                             theorem {id}_ok : check ({id}.hiding {id}_observed) = true := by decide\n\n\
                             /-- $$\\operatorname{{check}}(\\mathtt{{{id}}}) = \\mathsf{{false}}$$\n\n\
                             With the observed state counted, the schedule is not equivalent: it changes that state \
                             as sequential code would not. -/\n\
                             theorem {id}_strict : check {id} = false := by decide\n",
                            obs.join(", "),
                            interner.places(&observed),
                        );
                    }
                    (Err(_), Err(pair)) => {
                        let target = if observed.is_empty() {
                            id.clone()
                        } else {
                            let _ = write!(
                                out,
                                "\ndef {id}_observed : List Place := {}\n",
                                interner.places(&observed)
                            );
                            format!("({id}.hiding {id}_observed)")
                        };
                        if planted {
                            rejected += 1;
                        } else {
                            eprintln!(
                                "{file}: `{name}`, region {r}: psync's schedule is unsafe with the places the compiler found: {}",
                                why(pair)
                            );
                            failed = true;
                        }
                        let _ = write!(
                            out,
                            "\n/-- $$\\operatorname{{check}}(\\mathtt{{{id}}}) = \\mathsf{{false}}$$\n\n\
                             The schedule psync generated for `{name}` ({file}, region {r}) is **not** safe: with \
                             what the compiler found its calls do, {}. This file is expected to hold such \
                             schedules (`--expect-unsafe`); `cargo psync check` reports them. -/\n\
                             theorem {id}_rejected : check {target} = false := by decide\n",
                            why(pair).replace('$', "\\$")
                        );
                    }
                }
                if let Some((text, d_ids)) = &distinct_nodes {
                    premised += 1;
                    let d = format!("{id}_files_distinct");
                    let _ = write!(
                        out,
                        "\n/-- `{id}` under the premise `files = \"distinct\"` (in `psync.toml`): differently \
                         spelled paths name different files. The build does not check it: by default they may \
                         name one file, and `{id}` cuts the files no gate compares back to `w/fs`. -/\n\
                         def {d} : Cert where\n  nodes := [\n{}]\n  levels := [{}]{holes}\n",
                        text.join(",\n"),
                        levels.join(", ")
                    );
                    let hidden_d: Vec<Ids> = d_ids.iter().map(|n| hide(n, &observed_ids)).collect();
                    let (theorem, claim) = if check(&interner.1, d_ids, &levels_ids).is_ok() {
                        (format!("{d}_ok"), format!("check {d} = true"))
                    } else if check(&interner.1, &hidden_d, &levels_ids).is_ok() {
                        let _ = write!(
                            out,
                            "\ndef {d}_observed : List Place := {}\n",
                            interner.places(&observed)
                        );
                        (
                            format!("{d}_ok"),
                            format!("check ({d}.hiding {d}_observed) = true"),
                        )
                    } else {
                        (format!("{d}_rejected"), format!("check {d} = false"))
                    };
                    let _ = write!(out, "\ntheorem {theorem} : {claim} := by decide\n");
                }
            }
        }
    }
    out.push_str("\nend PsyncCerts\n");
    let resting = rows.iter().filter(|r| r.certified() && r.declared).count();
    let opaque = rows
        .iter()
        .filter(|r| r.certified() && !r.declared && !r.opaque_libraries.is_empty())
        .count();
    let from_facts = rows.iter().filter(|r| r.certified()).count() - resting - opaque;
    let summary = format!(
        "psync-cert: {count} certificate(s) from {} file(s), each of a validated region: {proved} safe, {hidden} safe but for observed state, {rejected} rejected as expected{}; certified: {from_facts} from the compiler's facts alone, {resting} resting on declarations or shipped premises, {opaque} given library opacity; {premised} also under `files = \"distinct\"`; {unvalidated} region(s) not validated, not certified",
        files.len(),
        match facts {
            Some(t) => format!(" ({} call facts)", t.len()),
            None => " (no compiler facts)".into(),
        }
    );
    Output {
        lean: out,
        index,
        rows,
        summary,
        failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CertNode, LoopCertNodes, LoopReport};

    fn place(p: &str) -> Vec<String> {
        p.split('/').map(str::to_string).collect()
    }

    fn node(reads: &[&str], writes: &[&str]) -> CertNode {
        CertNode {
            reads: reads.iter().map(|p| place(p)).collect(),
            writes: writes.iter().map(|p| place(p)).collect(),
            observed: Vec::new(),
        }
    }

    /// `fan_out`'s shape (`verify/LoopRegion.lean`, `fanOut`): each item's prefix reads its item
    /// and writes its own output and exit slot; the rest pushes to `out`.
    fn fan_out() -> LoopCertNodes {
        LoopCertNodes {
            pre: node(&["n/item/$item", "w/io"], &["n/doubled/$item", "x/$item"]),
            rest: node(&["n/doubled/$item", "x/$item", "p/out"], &["p/out"]),
            exits: true,
            own: vec![place("n/doubled/$item"), place("x/$item")],
            ..Default::default()
        }
    }

    fn verdict(cert: &LoopCertNodes) -> (Verdict, String) {
        verdict_of(cert, "loop prefix 1 rest 1 exits 0")
    }

    fn verdict_of(cert: &LoopCertNodes, plan: &str) -> (Verdict, String) {
        let mut out = String::new();
        let mut interner = Interner(HashMap::new(), Default::default());
        let l = LoopReport {
            plan: plan.into(),
            ..Default::default()
        };
        let v = emit_loop(&mut out, &mut interner, "l1", "t", &l, cert, "", false);
        (v, out)
    }

    /// The guard of GOALS §2(s), as in loco's `doctor::run_all`: the tokens overlap two calls
    /// (here reads of two different files, so that their guesses touch no service), and the
    /// compiler finds that both write a database, one through sea_orm and one through sqlx. Two
    /// API types may reach one server, so the schedule is unsafe. Against standard output (a
    /// resource of the process, apart from every external one) it is certified. Mutant: an
    /// external service's place per type (`w/svc/ext/<type>`) certifies the first.
    #[test]
    fn two_writes_through_two_api_types_of_one_backend_are_not_certified() {
        let dir = std::env::temp_dir().join(format!("psync-cert-services-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("doctor.rs");
        let src = "#[psync::graph]\npub async fn run_all() -> Result<(), E> {\n    \
                   let a = tokio::fs::read_to_string(\"a.txt\").await;\n    \
                   let b = tokio::fs::read_to_string(\"b.txt\").await;\n    Ok(())\n}\n";
        std::fs::write(&path, src).unwrap();
        let file = std::fs::canonicalize(&path).unwrap().display().to_string();
        let function: syn::ItemFn = syn::parse_str(src).unwrap();
        let report = crate::transform_fn(&mut function.clone(), &crate::Options::default());
        let region = report.regions.first().expect("a region");
        assert!(
            region.changed,
            "the tokens overlap the reads: {}",
            region.plan
        );
        let verdict = |second: &str| {
            let db = "svc:<sea_orm::DatabaseConnection as ConnectionTrait>\x1fw\x1f";
            let out = certify(&Input {
                files: vec![file.clone()],
                facts: format!(
                    "{file}:3:13\tread_to_string\t0\t0\t{db}\n\
                     {file}:4:13\tread_to_string\t0\t0\t{second}\n"
                ),
                validated: format!("{file}\trun_all\t{}\ttokens\n", region.plan),
                ..Input::default()
            });
            out.rows
                .into_iter()
                .find(|r| r.what == "region 0")
                .map(|r| r.verdict)
        };
        let sqlx = verdict("svc:sqlx::query::Query::<'q, DB, A>\x1fw\x1f");
        let stdout = verdict("output\x1fw\x1f");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(sqlx, Some(Verdict::Unsafe));
        assert_eq!(stdout, Some(Verdict::Safe));
    }

    #[test]
    fn a_loop_whose_items_are_independent_is_certified() {
        let (v, lean) = verdict(&fan_out());
        assert_eq!(v, Verdict::Safe, "{lean}");
        assert!(
            lean.contains("theorem l1_ok : PsyncLoop.checkLoop l1 = true"),
            "{lean}"
        );
    }

    /// Mutant (`rp`): the prefix reads `out`, which earlier items' rests write.
    #[test]
    fn a_prefix_that_reads_what_the_rest_writes_is_rejected() {
        let mut c = fan_out();
        c.pre.reads.push(place("p/out"));
        let (v, lean) = verdict(&c);
        assert_eq!(
            v,
            Verdict::NotCertified(
                "a prefetched loop whose certificate is rejected: rp (P3)".into()
            ),
            "{lean}"
        );
        assert!(lean.contains("theorem l1_rejected"), "{lean}");
    }

    /// Mutant (`pp`, P3a): the prefix's output is not per item, so the items' prefixes collide.
    #[test]
    fn a_prefix_writing_one_object_for_every_item_is_rejected() {
        let mut c = fan_out();
        c.pre.writes = vec![place("w/fs/log"), place("x/$item")];
        c.speculate = true;
        let (v, _) = verdict(&c);
        assert_eq!(
            v,
            Verdict::NotCertified(
                "a prefetched loop whose certificate is rejected: pp (P3)".into()
            )
        );
        // The same write to the item's own file: distinct items (P3a) keep them apart.
        c.pre.writes = vec![place("w/fs/log/$item"), place("x/$item")];
        assert_eq!(verdict(&c).0, Verdict::Safe);
    }

    /// Mutant (`deadOK`): the prefix may exit and writes the world, so later items' prefixes
    /// would write past an exit; `speculate` says that is harmless.
    #[test]
    fn a_prefix_that_exits_and_writes_needs_speculate() {
        let mut c = fan_out();
        c.pre.writes.push(place("w/fs/out/$item"));
        assert_eq!(
            verdict(&c).0,
            Verdict::NotCertified(
                "a prefetched loop whose certificate is rejected: deadOK (P3)".into()
            )
        );
        c.speculate = true;
        assert_eq!(verdict(&c).0, Verdict::Safe);
    }

    /// Mutant (`rc`, fission): the carried part reads what earlier items' rests write.
    #[test]
    fn a_carried_part_that_reads_the_rest_is_rejected() {
        let mut c = fan_out();
        c.carried = node(&["p/out"], &["n/batch/$item"]);
        assert_eq!(
            verdict(&c).0,
            Verdict::NotCertified(
                "a prefetched loop whose certificate is rejected: rc (P3)".into()
            )
        );
    }

    /// Observed state is hidden, and the verdict says so.
    #[test]
    fn observed_state_is_hidden() {
        let mut c = fan_out();
        c.pre.writes.push(place("h/ACTIVE"));
        c.pre.observed.push(place("h/ACTIVE"));
        c.speculate = true;
        let (v, lean) = verdict(&c);
        assert_eq!(v, Verdict::SafeButObserved, "{lean}");
        assert!(lean.contains("`h/ACTIVE`"), "{lean}");
    }

    /// The generator marks the item's own places: the loop's bindings, the prefix's output and
    /// exit slot, and the effect whose target is computed from the item.
    /// `dead` after fission: the places of a parameter the function owns, which die when the
    /// function exits. `$k` is the parameter's type, `$exit` the carried part's way out.
    fn dead_of(f: syn::ItemFn) -> Vec<Vec<String>> {
        let mut f = f;
        let r = crate::transform_fn(&mut f, &crate::Options::default());
        let l = r
            .loops
            .iter()
            .find(|l| l.changed)
            .expect("the loop is prefetched");
        let c = l.cert.as_ref().expect("a loop certificate");
        assert!(c.fission, "not split: {}", quote::quote!(#f));
        c.dead.clone()
    }

    /// A guess inside a prefetched loop, in a region around it, is reported at the loop's line in
    /// the source, not at the macro's call site (line 1): kube-client's `Discovery::run` listed
    /// `query_apis (line 1)`.
    #[test]
    fn a_guess_in_a_rewritten_loop_has_its_source_line() {
        let mut f: syn::ItemFn = syn::parse_str(
            "async fn f(c: &C, xs: Vec<u32>) -> Result<u32, E> {
                let a = c.fetch_first().await?;
                let mut out = Vec::new();
                for x in xs {
                    let r = c.fetch_one(x).await?;
                    out.push(r);
                }
                let b = c.fetch_last().await?;
                Ok(a + b + out.len() as u32)
            }",
        )
        .unwrap();
        let r = crate::transform_fn(&mut f, &crate::Options::default());
        let guessed: Vec<&(usize, String)> = r.regions.iter().flat_map(|g| &g.guessed).collect();
        assert!(
            guessed.iter().any(|(_, g)| g.starts_with("fetch_one")),
            "{guessed:?}"
        );
        assert!(guessed.iter().all(|(l, _)| *l > 1), "{guessed:?}");
    }

    /// What a function declares is printed as a premise: nothing checks it.
    #[test]
    fn declared_effects_are_a_printed_premise() {
        let mut c = crate::effects::Config::default();
        assert_eq!(declared_premise(&c), None);
        c.reads = vec!["list_api_groups".into(), "query_apis".into()];
        c.calls = Some(crate::effects::Calls::Read);
        let p = declared_premise(&c).expect("a premise");
        assert!(
            p.contains("`effects(read(list_api_groups, query_apis))` and `calls = read`"),
            "{p}"
        );
        assert!(p.contains("trusted and not checked"), "{p}");
    }

    #[test]
    fn an_owned_parameter_dies_with_the_function() {
        let dead = dead_of(syn::parse_quote! {
            async fn f(mut pending: BTreeMap<u32, String>, tables: Vec<u32>) -> Result<usize, E> {
                let mut written = 0;
                for table in tables {
                    let Some(path) = pending.remove(&table) else { continue; };
                    if path.is_empty() { return Err(E); }
                    written += tokio::fs::read(&path).await?.len();
                }
                Ok(written)
            }
        });
        assert!(
            dead.iter()
                .any(|p| p.get(1).is_some_and(|n| n == "pending")),
            "{dead:?}"
        );
    }

    /// Mutants, one per rule: each leaves `dead` empty.
    #[test]
    fn a_borrowed_moved_shadowed_or_broken_out_parameter_is_not_dead() {
        // Borrowed from the caller: it outlives the exit.
        let borrowed = dead_of(syn::parse_quote! {
            async fn f(pending: &mut BTreeMap<u32, String>, tables: Vec<u32>) -> Result<usize, E> {
                let mut written = 0;
                for table in tables {
                    let Some(path) = pending.remove(&table) else { continue; };
                    if path.is_empty() { return Err(E); }
                    written += tokio::fs::read(&path).await?.len();
                }
                Ok(written)
            }
        });
        assert_eq!(borrowed, Vec::<Vec<String>>::new());
        // A `break`: the function goes on, and so does `pending`.
        let broken = dead_of(syn::parse_quote! {
            async fn f(mut pending: BTreeMap<u32, String>, tables: Vec<u32>) -> Result<usize, E> {
                let mut written = 0;
                for table in tables {
                    let Some(path) = pending.remove(&table) else { continue; };
                    if path.is_empty() { break; }
                    written += tokio::fs::read(&path).await?.len();
                }
                Ok(written + pending.len())
            }
        });
        assert_eq!(broken, Vec::<Vec<String>>::new());
        // Moved into the returned value.
        let moved = dead_of(syn::parse_quote! {
            async fn f(mut pending: BTreeMap<u32, String>, tables: Vec<u32>) -> Result<usize, E> {
                let mut written = 0;
                for table in tables {
                    let Some(path) = pending.remove(&table) else { continue; };
                    if path.is_empty() { return Err(E::Left(pending)); }
                    written += tokio::fs::read(&path).await?.len();
                }
                Ok(written)
            }
        });
        assert_eq!(moved, Vec::<Vec<String>>::new());
        // A handle, not an owning type: its value is shared, and outlives the function.
        for (ty, owning) in [
            (syn::parse_quote!(BTreeMap<u32, String>), true),
            (syn::parse_quote!(Vec<Option<u64>>), true),
            (syn::parse_quote!(Arc<Mutex<BTreeMap<u32, String>>>), false),
            (syn::parse_quote!(Vec<Rc<RefCell<u32>>>), false),
            (syn::parse_quote!(&mut Vec<u32>), false),
            (syn::parse_quote!(File), false),
        ] {
            let t: syn::Type = ty;
            assert_eq!(crate::owning(&t), owning, "{}", quote::quote!(#t));
        }
    }

    #[test]
    fn the_generator_marks_each_items_own_places() {
        let mut f: syn::ItemFn = syn::parse_quote! {
            async fn f(names: Vec<String>) -> Result<Vec<u64>, E> {
                let mut out = Vec::new();
                for name in names {
                    let size = tokio::fs::read(&name).await?.len();
                    out.push(size);
                }
                Ok(out)
            }
        };
        let r = crate::transform_fn(&mut f, &crate::Options::default());
        let l = r
            .loops
            .iter()
            .find(|l| l.changed)
            .expect("the loop is prefetched");
        assert_eq!(l.plan, "loop prefix 1 rest 1 exits 0");
        let c = l.cert.as_ref().expect("a loop certificate");
        let has = |ps: &[Vec<String>], p: &str| ps.contains(&place(p));
        assert!(has(&c.pre.writes, "n/size/$item"), "{c:#?}");
        assert!(has(&c.pre.writes, "x/$item"), "{c:#?}");
        assert!(has(&c.pre.reads, "n/name/$item"), "{c:#?}");
        assert!(
            c.pre
                .reads
                .iter()
                .any(|p| p[0] == "w" && p.last().unwrap() == "$item"),
            "the read of the item's file is the item's own: {c:#?}"
        );
        assert!(
            has(&c.rest.writes, "p/out") && has(&c.rest.reads, "x/$item"),
            "{c:#?}"
        );
        assert_eq!(c.own, vec![place("n/size/$item"), place("x/$item")]);
        assert!(c.exits && c.item_targets);
    }

    /// The qualifications before the certificate: validated, then no guessed call.
    #[test]
    fn a_loop_needs_validation_and_no_guess() {
        let l = LoopReport {
            plan: "loop prefix 1 rest 1 exits none".into(),
            ..Default::default()
        };
        assert!(loop_unqualified(&l, &[], false).contains("not validated"));
        let guessed = [(3, "fetch (no complete fact)".to_string())];
        assert_eq!(
            loop_unqualified(&l, &guessed, true),
            "a prefetched loop, guessed: fetch (no complete fact) (line 3)"
        );
    }

    /// Rests on threads (`… streamed par`): `checkParRests` adds `rr`. `fan_out`'s rests all
    /// push to `out`, so they fail it; rests that write only their item's place pass.
    #[test]
    fn rests_on_threads_need_rr() {
        let (v, lean) = verdict_of(&fan_out(), "loop prefix 1 rest 1 exits 0 streamed par");
        assert!(
            matches!(&v, Verdict::NotCertified(why) if why.contains("rr")),
            "{v:?}\n{lean}"
        );
        assert!(
            lean.contains("theorem l1_rejected : PsyncLoop.checkParRests l1 = false"),
            "{lean}"
        );
        let own = LoopCertNodes {
            rest: node(&["n/doubled/$item"], &["n/file/$item"]),
            ..fan_out()
        };
        let (v, lean) = verdict_of(&own, "loop prefix 1 rest 1 exits 0 streamed par");
        assert_eq!(v, Verdict::Safe, "{lean}");
        assert!(
            lean.contains("theorem l1_ok : PsyncLoop.checkParRests l1 = true")
                && lean.contains("ParLoopRegion.agree_par"),
            "{lean}"
        );
        // Streamed but on one thread, the same rests need no `rr`.
        let (v, _) = verdict_of(&fan_out(), "loop prefix 1 rest 1 exits 0 streamed");
        assert_eq!(v, Verdict::Safe);
    }

    /// A loop with streamed rests is certified by the same check, and its Lean says which
    /// theorem gives the certificate its meaning for that order.
    #[test]
    fn a_streamed_loop_is_certified_by_the_same_check() {
        let (v, lean) = verdict_of(&fan_out(), "loop prefix 1 rest 1 exits 0 streamed");
        assert_eq!(v, Verdict::Safe, "{lean}");
        assert!(lean.contains("LoopRegion.agree_streamed"), "{lean}");
        let (_, plain) = verdict(&fan_out());
        assert!(!plain.contains("agree_streamed"), "{plain}");
        // Mutant (`rp`) streamed: still rejected.
        let mut c = fan_out();
        c.pre.reads.push(place("p/out"));
        let (v, lean) = verdict_of(&c, "loop prefix 1 rest 1 exits 0 streamed");
        assert_ne!(v, Verdict::Safe, "{lean}");
    }
}
