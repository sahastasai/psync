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
    pub file: String,
    pub function: String,
    /// `region N`, or `loop at line L`.
    pub what: String,
    /// The certificate's name in the Lean module, if one was written.
    pub id: Option<String>,
    pub verdict: Verdict,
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
        "import Cert\n\n/-! Certificates generated by `psync-cert`; do not edit. -/\n\nnamespace PsyncCerts\nopen PsyncCert\n",
    );
    let mut interner = Interner(HashMap::new(), Default::default());
    let (mut count, mut failed) = (0usize, false);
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
            for l in report.loops.iter().filter(|l| l.changed) {
                let line = l.prefetched_lines.first().map_or(0, |&(a, _)| a);
                rows.push(Row {
                    file: file.clone(),
                    function: name.clone(),
                    what: format!("loop at line {line}"),
                    id: None,
                    verdict: Verdict::NotCertified(
                        "a prefetched loop: loops are not in the modelled language yet (P3)".into(),
                    ),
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
                    premises(region, &cert, &input.plan_run),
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
    let summary = format!(
        "psync-cert: {count} certificate(s) from {} file(s), each of a validated region: {proved} safe, {hidden} safe but for observed state, {rejected} rejected as expected{}; {premised} also under `files = \"distinct\"`; {unvalidated} region(s) not validated, not certified",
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
