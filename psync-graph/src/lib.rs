//! Dependency analysis and code generation behind `#[psync::graph]`.
//!
//! This is Phase I step 2 of the psync proposal: a source-level pass that finds the awaits of an
//! async function which do not depend on each other and runs them concurrently. It sees tokens
//! only, so it is deliberately conservative, and the Rust compiler still type- and borrow-checks
//! everything it generates (two branches that both need `&mut x` fail to compile; they never race).
//!
//! # Pipeline
//!
//! For every block of async code, innermost first (`rewrite.rs`):
//!
//! 1. **Classify** each statement (`classify.rs`) as a movable *node* or a *barrier* that stays in
//!    place. Nodes are bindings, awaits, and ordinary statements (*effects*, kept in order with
//!    each other). Barriers are block values, lock acquisitions, sleeps, and code psync cannot
//!    rewrite (exits hidden in macros, `yield`).
//! 2. **Expose** awaits hidden inside larger statements by hoisting them into bindings, in
//!    evaluation order (`hoist.rs`).
//! 3. **Graph** each run of nodes between barriers (`schedule.rs`): an edge where one node reads a
//!    binding another defines, where their accesses to a variable or field conflict
//!    (`access.rs`), where their effects on files, services, the network, processes or the
//!    environment conflict (`effects.rs`), before a write that an earlier exit could skip, and
//!    between ordinary statements.
//! 4. **Schedule**: single-predecessor runs fuse into chains; the chains of each level run
//!    concurrently, and their bindings are handed back in program order.
//! 5. **Loops** (`loops.rs`): iterations' awaited prefixes run up to `bound` ahead while the rest of
//!    each body runs in order; loop-carried state is split into a first pass (*fission*); work
//!    behind an early-exit guard runs ahead when the guard would not exit.
//!
//! # What stays the same
//!
//! Results, bindings and early exits. A `?`, `return`, `break` or `continue` inside a node stops
//! that node's chain and is performed after the join in program order (`exits.rs`), so the
//! function exits from the same place with the same value. Recognized writes (`fs::write`,
//! `api.delete`, `s3.put_object`, processes) never start before an earlier exit, and operations on
//! one file or service keep their order (`effects.rs`). What can still differ is unclassified
//! awaited work that sequential code would have skipped after an exit: by adding the attribute,
//! the programmer asserts that such calls tolerate running speculatively; `explain` lists them and
//! `strict` treats them as writes. Ordinary statements never move past each other, and locks,
//! permits, transactions, sleeps and order-sensitive calls (`send`, `write`, `recv`, ...) keep
//! their order.
//!
//! # Hints
//!
//! Where tokens cannot show what the programmer knows:
//!
//! - `#[psync::seq]` on a statement keeps it in place.
//! - `#[psync::fresh]` on a `let` makes each concurrent branch evaluate the initializer again
//!   (`let pool = &mut context.pool();` gives every query its own connection).
//! - `#[psync::independent]` on a loop asserts that iterations do not depend on each other
//!   (needed for `while` loops, whose condition psync cannot reason about); on a statement, that
//!   its effects commute with those around it.
//! - `#[psync::speculate]` on a statement or loop asserts that its writes may run although
//!   sequential code would have exited first (idempotent uploads, cache fills).
//!
//! Function options: `bound = N`, `explain`, `off`, `strict` (unclassified awaited calls are
//! writes), `speculate`, `effects(read(..), write(..), ordered(..))` (extra verbs), `crate = path`.
//!
//! `#[psync::graph(off)]` compiles the function as written, for comparisons; building with the
//! environment variable `PSYNC_GRAPH=off` does the same for every annotated function.

mod access;
#[cfg(feature = "cli")]
pub mod cert;
mod classify;
#[cfg(feature = "cli")]
pub mod cli;
mod effects;
pub mod facts;
mod gates;

extern crate proc_macro;
mod exits;
mod hoist;
mod loops;
pub mod predict;
mod profile;
mod rewrite;
mod schedule;
mod specs;
pub mod touches;

use classify::{Scope, is_psync_attr, pat_idents};
pub use effects::Config as EffectConfig;
pub use effects::{Calls, Verb, fs_reads, verb_of};
use proc_macro2::TokenStream;
use quote::{ToTokens, quote};
use syn::{
    Expr, ItemFn, Local, parse::Parser, punctuated::Punctuated, visit::Visit, visit_mut::VisitMut,
};

/// Options from `#[psync::graph(bound = N, explain, off, crate = path)]`.
#[derive(Clone, Debug)]
pub struct Options {
    /// Compile the function as written (hints are only removed), for comparisons.
    pub off: bool,
    /// Maximum loop iterations running ahead at once (default 16).
    pub bound: usize,
    /// Print the dependency graph to stderr at expansion time.
    pub explain: bool,
    /// Path to the psync crate in generated code (default `::psync`).
    pub krate: TokenStream,
    /// `strict`, `speculate` and `effects(read(..), write(..), ordered(..))`.
    pub effects: EffectConfig,
    /// `yield_every = N`: every loop of async code yields to the executor every `N` iterations.
    pub yield_every: Option<u32>,
    /// Compile the function as written, timing every statement that awaits (`psync::profile`).
    pub profile: bool,
    /// Files are compared by what they are (device and inode, resolved path) at run time, not by
    /// how their paths are spelled. On by default; `path_text` turns it off.
    pub owned_files: bool,
    /// `baseline = resync`: schedule the way an earlier tool would, for comparisons only.
    pub baseline: Option<Baseline>,
    /// `snapshot(kv)`: run the body against a `psync::snapshot::Snapshot` of `kv`, commit at the
    /// end if nothing it read has changed, and run it again in program order if something has.
    pub snapshot: Option<syn::Ident>,
}

/// Earlier tools' rules, applied to the same code so their speedups can be measured against
/// psync's (book: *What is new, and what is not*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Baseline {
    /// ReSynchronizer (Arteca, Tip and Schäfer, ECOOP 2021): awaits are started early and awaited
    /// late within one block, never across a loop or a branch; effects are one per environment
    /// (all files, all network), so any write orders every access to its environment; no
    /// run-time checks and no hints.
    Resync,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            off: false,
            bound: 16,
            explain: false,
            krate: quote!(::psync),
            effects: EffectConfig::default(),
            yield_every: None,
            profile: false,
            owned_files: true,
            baseline: None,
            snapshot: None,
        }
    }
}

/// The three forms an option takes: `name`, `name(..)`, `name = value`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Form {
    Flag,
    List,
    Value,
}

/// Every option `#[psync::graph(..)]` accepts: its name, its form, how the error message shows
/// it, and an example that parses. [`Options::parse`] accepts an option only if it is listed
/// here, and builds its error message from this table; the test `every_listed_option_parses`
/// parses each example, so a listed option the parser does not handle fails it. The two cannot
/// drift apart.
const OPTIONS: &[(&str, Form, &str, &str)] = &[
    ("bound", Form::Value, "bound = N", "bound = 4"),
    ("explain", Form::Flag, "explain", "explain"),
    ("off", Form::Flag, "off", "off"),
    ("strict", Form::Flag, "strict", "strict"),
    ("guess", Form::Flag, "guess", "guess"),
    (
        "guess",
        Form::Value,
        "guess = none | verbs | all",
        "guess = verbs",
    ),
    (
        "calls",
        Form::Value,
        "calls = read | write | write_independent | independent",
        "calls = read",
    ),
    ("speculate", Form::Flag, "speculate", "speculate"),
    (
        "effects",
        Form::List,
        "effects(read(..), write(..), ordered(..))",
        "effects(read(a), write(b), ordered(c))",
    ),
    ("observe", Form::List, "observe(x, ..)", "observe(log)"),
    (
        "consistency",
        Form::Value,
        "consistency = strict | assumed",
        "consistency = strict",
    ),
    ("snapshot", Form::List, "snapshot(kv)", "snapshot(kv)"),
    (
        "baseline",
        Form::Value,
        "baseline = resync",
        "baseline = resync",
    ),
    (
        "yield_every",
        Form::Value,
        "yield_every = N",
        "yield_every = 8",
    ),
    ("profile", Form::Flag, "profile", "profile"),
    ("owned_files", Form::Flag, "owned_files", "owned_files"),
    ("path_text", Form::Flag, "path_text", "path_text"),
    ("crate", Form::Value, "crate = path", "crate = ::psync"),
];

/// An option's name and form, as written.
fn shape(meta: &syn::Meta) -> (String, Form) {
    let (path, form) = match meta {
        syn::Meta::Path(p) => (p, Form::Flag),
        syn::Meta::List(l) => (&l.path, Form::List),
        syn::Meta::NameValue(nv) => (&nv.path, Form::Value),
    };
    (path.to_token_stream().to_string(), form)
}

/// "expected `bound = N`, `explain`, .. or `crate = path`", from [`OPTIONS`].
fn expected_options() -> String {
    let shown: Vec<String> = OPTIONS
        .iter()
        .map(|(_, _, s, _)| format!("`{s}`"))
        .collect();
    let (last, rest) = shown.split_last().expect("options");
    format!("expected {} or {last}", rest.join(", "))
}

impl Options {
    /// Parse the attribute's arguments.
    pub fn parse(attr: TokenStream) -> syn::Result<Self> {
        let mut options = Options::default();
        if let Some(level) = effects::Guess::from_env() {
            options.effects.guess = level;
        }
        let metas = Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated.parse2(attr)?;
        for meta in metas {
            let (name, form) = shape(&meta);
            if !OPTIONS.iter().any(|(n, f, ..)| *n == name && *f == form) {
                return Err(syn::Error::new_spanned(meta, expected_options()));
            }
            match &meta {
                syn::Meta::Path(p) if p.is_ident("explain") => options.explain = true,
                syn::Meta::List(l) if l.path.is_ident("snapshot") => {
                    let kv: syn::Ident = l.parse_args()?;
                    options.effects.snapshot = Some(kv.to_string());
                    options.snapshot = Some(kv);
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("consistency") => match &nv.value {
                    Expr::Path(p) if p.path.is_ident("strict") => {
                        options.effects.consistency_strict = true
                    }
                    Expr::Path(p) if p.path.is_ident("assumed") => {}
                    v => {
                        return Err(syn::Error::new_spanned(
                            v,
                            "expected `consistency = strict` or `consistency = assumed`",
                        ));
                    }
                },
                syn::Meta::Path(p) if p.is_ident("off") => options.off = true,
                syn::Meta::Path(p) if p.is_ident("profile") => options.profile = true,
                syn::Meta::Path(p) if p.is_ident("owned_files") => options.owned_files = true,
                syn::Meta::Path(p) if p.is_ident("path_text") => options.owned_files = false,
                syn::Meta::Path(p) if p.is_ident("strict") => options.effects.strict = true,
                syn::Meta::Path(p) if p.is_ident("guess") => {
                    options.effects.guess = effects::Guess::All;
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("guess") => {
                    use effects::Guess;
                    let name = match &nv.value {
                        Expr::Path(p) => p.path.get_ident().map(|i| i.to_string()),
                        _ => None,
                    };
                    options.effects.guess = match name.as_deref() {
                        Some("none") => Guess::None,
                        Some("verbs") => Guess::Verbs,
                        Some("all") => Guess::All,
                        _ => {
                            return Err(syn::Error::new_spanned(
                                &nv.value,
                                "expected `guess`, `guess = verbs`, `guess = all` or `guess = none`",
                            ));
                        }
                    };
                }
                syn::Meta::Path(p) if p.is_ident("speculate") => options.effects.speculate = true,
                syn::Meta::List(list) if list.path.is_ident("effects") => {
                    list.parse_nested_meta(|kind| {
                        let target = if kind.path.is_ident("read") {
                            &mut options.effects.reads
                        } else if kind.path.is_ident("write") {
                            &mut options.effects.writes
                        } else if kind.path.is_ident("ordered") {
                            &mut options.effects.ordered
                        } else {
                            return Err(
                                kind.error("expected `read(..)`, `write(..)` or `ordered(..)`")
                            );
                        };
                        kind.parse_nested_meta(|verb| {
                            let name = verb
                                .path
                                .get_ident()
                                .ok_or_else(|| verb.error("expected a method or function name"))?;
                            target.push(name.to_string());
                            Ok(())
                        })
                    })?;
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("calls") => {
                    use crate::effects::Calls;
                    let name = match &nv.value {
                        Expr::Path(p) => p.path.get_ident().map(|i| i.to_string()),
                        _ => None,
                    };
                    options.effects.calls = Some(match name.as_deref() {
                        Some("read") => Calls::Read,
                        Some("write") => Calls::Write,
                        Some("write_independent") => Calls::WriteIndependent,
                        Some("independent") => Calls::Independent,
                        _ => {
                            return Err(syn::Error::new_spanned(
                                &nv.value,
                                "expected `calls = read`, `write`, `write_independent` or \
                                 `independent`",
                            ));
                        }
                    });
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("baseline") => match &nv.value {
                    Expr::Path(p) if p.path.is_ident("resync") => {
                        options.baseline = Some(Baseline::Resync);
                    }
                    _ => {
                        return Err(syn::Error::new_spanned(
                            &nv.value,
                            "expected `baseline = resync`",
                        ));
                    }
                },
                // `observe(log, PEAK)`: hidden state measured on purpose.
                syn::Meta::List(list) if list.path.is_ident("observe") => {
                    list.parse_nested_meta(|name| {
                        let id = name
                            .path
                            .get_ident()
                            .ok_or_else(|| name.error("expected a binding or static name"))?;
                        options.effects.observe.push(id.to_string());
                        Ok(())
                    })?;
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("bound") => {
                    let Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Int(n),
                        ..
                    }) = &nv.value
                    else {
                        return Err(syn::Error::new_spanned(
                            &nv.value,
                            "bound must be an integer",
                        ));
                    };
                    options.bound = n.base10_parse()?;
                    if options.bound == 0 {
                        return Err(syn::Error::new_spanned(n, "bound must be at least 1"));
                    }
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("yield_every") => {
                    let Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Int(n),
                        ..
                    }) = &nv.value
                    else {
                        return Err(syn::Error::new_spanned(
                            &nv.value,
                            "yield_every must be an integer",
                        ));
                    };
                    let n: u32 = n.base10_parse()?;
                    if n == 0 {
                        return Err(syn::Error::new_spanned(
                            nv,
                            "yield_every must be at least 1",
                        ));
                    }
                    options.yield_every = Some(n);
                }
                syn::Meta::NameValue(nv) if nv.path.is_ident("crate") => {
                    options.krate = nv.value.to_token_stream();
                }
                // Listed in `OPTIONS` but not parsed: `every_listed_option_parses` fails.
                _ => {
                    return Err(syn::Error::new_spanned(
                        meta,
                        format!("psync: option `{name}` is listed but not parsed"),
                    ));
                }
            }
        }
        Ok(options)
    }
}

/// What the analysis found, for `explain` and external tooling (`psync-expand`).
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "cli", derive(serde::Serialize))]
pub struct Report {
    /// Every region with two or more awaits that was analyzed.
    pub regions: Vec<RegionReport>,
    /// Every `for` loop considered for prefetching.
    pub loops: Vec<LoopReport>,
    /// Await-containing statements kept in place, with the reason.
    pub barriers: Vec<String>,
    /// Unclassified calls were taken as writes (`strict`, or `calls = write..`).
    pub unclassified_writes: bool,
}

/// The graph and schedule of one region.
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "cli", derive(serde::Serialize))]
pub struct RegionReport {
    /// The region's statements, in program order.
    pub nodes: Vec<NodeReport>,
    /// `(from, to, reason)`: `to` waits for `from`.
    pub edges: Vec<(usize, usize, String)>,
    /// Fused chains: node indices in program order.
    pub chains: Vec<Vec<usize>>,
    /// Chain indices that run concurrently, level by level.
    pub levels: Vec<Vec<usize>>,
    /// Some level runs two or more chains concurrently.
    pub changed: bool,
    /// `(line, call)`: awaited calls whose effect psync could not tell from their names. They are
    /// assumed to read, unless the function is `strict`.
    pub unclassified: Vec<(usize, String)>,
    /// `(line, call)`: calls whose effect a guess decided, not the compiler's facts, a declared
    /// spec or a shipped rule (a name's verb, an unclassified call taken as a read, a call the
    /// facts do not describe completely). `cargo psync cert` certifies no region with one (P1).
    pub guessed: Vec<(usize, String)>,
    /// The certificate of this region's schedule: each node's places (see `verify/Cert.lean`).
    /// With `chains` and `levels`, `psync-cert` turns it into a Lean check.
    pub cert: Vec<CertNode>,
    /// Pairs of chains that run concurrently because their computed file paths differ when
    /// written, and that are ordered at run time if the paths turn out to overlap.
    pub runtime_checks: usize,
    /// Services this region calls at once from two chains with no check: correct only if no
    /// other client depends on the order of those calls (premise P11a, `verify/Shared.lean`).
    pub relies: Vec<String>,
    /// The plan embedded in the expansion (`__PSYNC_PLAN_<region>`), when `changed`: what
    /// `cargo psync check` compares with the compiled code (P5).
    pub plan: String,
}

/// One node as a certificate describes it: the places it may read and write, each a path of
/// segments. Two nodes are independent when neither writes a place the other reads or writes, and
/// places overlap when one is a prefix of the other.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "cli", derive(serde::Serialize))]
pub struct CertNode {
    /// The places it reads, each as its segments.
    pub reads: Vec<Vec<String>>,
    /// The places it writes, each as its segments.
    pub writes: Vec<Vec<String>>,
    /// Those of its places that hold state measured on purpose (`#[psync::observed]`,
    /// `observe(..)`): listed, and hidden from the check that the schedule is equivalent.
    pub observed: Vec<Vec<String>>,
}

/// One node of a region.
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "cli", derive(serde::Serialize))]
pub struct NodeReport {
    /// The statement as `explain` prints it.
    pub label: String,
    /// It awaits: async I/O the schedule may overlap.
    pub awaits: bool,
    /// Synchronous code: it blocks, and may run on another thread.
    pub blocks: bool,
    /// Async code: CPU work marked `#[psync::par]`, which runs on a thread as its chain's tail.
    #[cfg_attr(feature = "cli", serde(skip_serializing_if = "std::ops::Not::not"))]
    pub par: bool,
    /// An ordinary statement with possible side effects: it keeps its order relative to other
    /// effects, and if it can exit early, later statements wait for it.
    pub effect: bool,
    /// It contains `?`, `return`, `break` or `continue` that leave the statement.
    pub exits: bool,
    /// The statement's first source line (0 when spans carry no location).
    pub line: usize,
    /// The statement's last line (`line` for one on a single line).
    pub end_line: usize,
    /// Its effects on files, the network, services, processes and the environment.
    pub effects: Vec<String>,
    /// Its writes may run ahead of earlier exits (`#[psync::speculate]`).
    pub speculate: bool,
}

impl From<&classify::Node> for NodeReport {
    fn from(n: &classify::Node) -> Self {
        Self {
            label: n.label.clone(),
            awaits: n.awaits,
            blocks: n.blocks,
            par: n.par,
            effect: n.effect,
            exits: n.exits,
            line: n.line,
            end_line: n.end_line,
            effects: n.effects.iter().map(effects::Effect::describe).collect(),
            speculate: n.speculate,
        }
    }
}

/// One `for` loop and whether its iterations were prefetched.
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "cli", derive(serde::Serialize))]
pub struct LoopReport {
    /// The loop as `explain` prints it.
    pub label: String,
    /// Labels of the statements run ahead for each iteration.
    pub prefetched: Vec<String>,
    /// Their first and last source lines (0 when spans carry no location).
    pub prefetched_lines: Vec<(usize, usize)>,
    /// Of those statements, the awaits hoisted out of a statement's operands (`x += f().await`):
    /// the awaited expression's first line and column and last line and column. The rest of that
    /// statement stays in the body.
    #[cfg_attr(feature = "cli", serde(skip_serializing_if = "Vec::is_empty"))]
    pub prefetched_cols: Vec<(usize, usize, usize, usize)>,
    /// It was a loop directly inside a loop, rewritten as one loop over the pairs.
    #[cfg_attr(feature = "cli", serde(skip_serializing_if = "std::ops::Not::not"))]
    pub flattened: bool,
    /// How many items' prefixes may run at once (`#[psync::graph(bound = ..)]`).
    pub bound: usize,
    /// Whether psync rewrote the loop (prefetched it); if not, `reason` says why.
    pub changed: bool,
    /// Why the loop was left alone.
    pub reason: String,
    /// For a prefetched loop whose items name their own files: `checked at run time`, or why
    /// that could not be checked and distinct items are assumed.
    pub check: String,
    /// First source line of the loop (0 when spans carry no location).
    pub line: usize,
    /// Last source line of the loop.
    pub end_line: usize,
    /// Services the prefetched iterations call at once with no check (see
    /// [`RegionReport::relies`]).
    pub relies: Vec<String>,
    /// For a prefetched loop, the plan it embeds (`__PSYNC_LOOP_<k>`) for `cargo psync check` to
    /// validate: `loop prefix P rest R exits E`, with `E` the prefix statements that can exit
    /// (`0,2`, or `none`).
    pub plan: String,
    /// Calls in the prefix or the rest whose effect a guess decided: (line, call), as
    /// [`RegionReport::guessed`].
    pub guessed: Vec<(usize, String)>,
    /// For a prefetched loop, its certificate's places (P3, `verify/LoopCert.lean`).
    pub cert: Option<LoopCertNodes>,
    /// Under `#[psync::stream]`: `streamed`, or why the rests still wait for every prefix.
    pub stream: String,
}

/// A prefetched loop's certificate before interning: `PsyncLoop.LoopCert` with places as
/// segments. The segment `$item` stands for the current item's own object: two items' `$item` at
/// the same position are different objects (premise P3a, distinct items).
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "cli", derive(serde::Serialize))]
pub struct LoopCertNodes {
    /// One item's prefix.
    pub pre: CertNode,
    /// One item's rest.
    pub rest: CertNode,
    /// One item's carried part (fission); empty without fission.
    pub carried: CertNode,
    /// The prefix may exit (`?`, `return`, `break`, a panic).
    pub exits: bool,
    /// `#[psync::speculate]`: its writes may run past a possible exit, by the user's promise.
    pub speculate: bool,
    /// `#[psync::independent]`: items do not depend on each other, by the user's promise.
    pub independent: bool,
    /// The prefix's own places: its outputs and its exit slot.
    pub own: Vec<Vec<String>>,
    /// The carried part may exit.
    pub carried_exits: bool,
    /// Places that die when the function exits early.
    pub dead: Vec<Vec<String>>,
    /// Some effect's target is per item (`$item` on a `w/..` place): the certificate relies on
    /// P3a for it, unless the generated code compares the targets at run time.
    pub item_targets: bool,
    /// The loop was split (fission): its carried part runs for every item first, as a plain loop.
    pub fission: bool,
}

/// Expand `#[psync::graph(attr)] item`.
pub fn expand(attr: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    let _kept = crate::effects::KeptScope;
    let mut options = Options::parse(attr)?;
    let mut function: ItemFn = syn::parse2(item)?;
    // `PSYNC_GRAPH=off` at build time compiles every annotated function as written, so one
    // source tree can be built both ways for comparison.
    if std::env::var("PSYNC_GRAPH").is_ok_and(|v| v == "off") {
        options.off = true;
    }
    if options.off || options.profile {
        function.attrs.retain(|a| !is_psync_attr(a, "graph"));
        schedule::StripHints.visit_block_mut(&mut function.block);
        if options.profile {
            profile::instrument(&mut function.block, &options.krate);
        }
        return Ok(function.into_token_stream());
    }
    prepare_specs(&function, &mut options)?;
    let toml = options.effects.specs.toml.clone();
    let report = transform_fn(&mut function, &options);
    // The schedule depends on `psync.toml`: make cargo rebuild when it changes.
    if let Some(path) = toml {
        function.block.stmts.insert(
            0,
            syn::parse_quote!(
                const _: &[u8] = include_bytes!(#path);
            ),
        );
    }
    // Verb-less names taken as reads: warn at every build, so an experiment does not stay.
    if options.effects.guess == effects::Guess::All {
        function.block.stmts.insert(
            0,
            syn::parse_quote!({
                #[deprecated(
                    note = "psync `guess`: calls psync cannot classify are taken as reads, \
                                which can be wrong; declare specs instead \
                                (psync.used.rs/guide/specs)"
                )]
                #[allow(non_upper_case_globals)]
                const psync_guess: () = ();
                #[allow(clippy::let_unit_value)]
                let _ = psync_guess;
            }),
        );
    }
    if options.explain {
        eprintln!(
            "psync::graph `{}`:\n{}",
            function.sig.ident,
            explain(&report)
        );
    }
    Ok(function.into_token_stream())
}

/// Collect the resource specs `function` is scheduled with (the crate's `psync.toml` and the
/// function's `#[psync::spec(..)]` first-use hints) into `options`. Fails when two declared specs
/// for the same method disagree, naming both.
pub fn prepare_specs(function: &ItemFn, options: &mut Options) -> syn::Result<()> {
    options.effects.specs = specs::prepare(function, None)?;
    Ok(())
}

/// [`prepare_specs`] for tools run outside cargo: `psync.toml` is looked for in `crate_dir`.
pub fn prepare_specs_in(
    function: &ItemFn,
    options: &mut Options,
    crate_dir: Option<&std::path::Path>,
) -> syn::Result<()> {
    options.effects.specs = specs::prepare(function, crate_dir)?;
    Ok(())
}

/// An owning std type, whose value the binding alone holds: no handle to anything else.
pub(crate) fn owning(ty: &syn::Type) -> bool {
    const OWNING: &[&str] = &[
        "Vec",
        "VecDeque",
        "BTreeMap",
        "BTreeSet",
        "HashMap",
        "HashSet",
        "BinaryHeap",
        "String",
        "Option",
        "u8",
        "u16",
        "u32",
        "u64",
        "u128",
        "usize",
        "i8",
        "i16",
        "i32",
        "i64",
        "i128",
        "isize",
        "bool",
        "char",
    ];
    let syn::Type::Path(p) = ty else { return false };
    p.qself.is_none()
        && p.path.segments.last().is_some_and(|s| {
            OWNING.contains(&s.ident.to_string().as_str())
                && match &s.arguments {
                    syn::PathArguments::None => true,
                    syn::PathArguments::AngleBracketed(a) => a.args.iter().all(|g| match g {
                        syn::GenericArgument::Type(t) => owning(t),
                        _ => false,
                    }),
                    _ => false,
                }
        })
}

/// Every name a pattern in a block binds.
struct BoundNames<'a>(&'a mut Vec<String>);

impl<'ast> syn::visit::Visit<'ast> for BoundNames<'_> {
    fn visit_pat_ident(&mut self, p: &'ast syn::PatIdent) {
        self.0.push(p.ident.to_string());
        syn::visit::visit_pat_ident(self, p);
    }
}

/// Rewrite every async block in `function` (its body if it is `async`, and any async blocks or
/// closures inside), returning what was found.
pub fn transform_fn(function: &mut ItemFn, options: &Options) -> Report {
    let mut scope = Scope {
        mutable: Default::default(),
        handles: Default::default(),
        owned: Default::default(),
        fresh: Default::default(),
        effects: options.effects.clone(),
        sync: function.sig.asyncness.is_none(),
    };
    for input in &function.sig.inputs {
        match input {
            // `&mut self` is a unique handle; `mut self` is an owned mutable binding.
            syn::FnArg::Receiver(r) if r.mutability.is_some() => {
                let set = if r.reference.is_some() {
                    &mut scope.handles
                } else {
                    &mut scope.mutable
                };
                set.insert("self".into());
            }
            syn::FnArg::Typed(t) => {
                let mut ids = Vec::new();
                pat_idents(&t.pat, &mut ids);
                let mut_ref = matches!(&*t.ty, syn::Type::Reference(r) if r.mutability.is_some());
                if let (syn::Pat::Ident(p), true) = (&*t.pat, owning(&t.ty))
                    && p.by_ref.is_none()
                    && p.subpat.is_none()
                {
                    scope.owned.insert(p.ident.to_string());
                }
                for (id, is_mut) in ids {
                    if mut_ref {
                        scope.handles.insert(id.to_string());
                    } else if is_mut {
                        scope.mutable.insert(id.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    Declarations(&mut scope).visit_block(&function.block);
    // A name bound again in the body may hold something else.
    {
        let mut bound = Vec::new();
        BoundNames(&mut bound).visit_block(&function.block);
        scope.owned.retain(|n| !bound.contains(n));
    }
    let original = options.snapshot.is_some().then(|| function.block.clone());
    let mut rewriter = rewrite::Rewriter {
        options,
        scope,
        report: Report::default(),
        // In a synchronous function the body itself is rewritten (Phase II).
        in_async: true,
        fresh: 0,
        refusal: None,
        loop_check: String::new(),
        loop_stream: String::new(),
        loop_plan: String::new(),
        loop_guessed: Vec::new(),
        loop_cert: None,
        loop_lines: Vec::new(),
        guard_lines: Default::default(),
        hoisted_spans: Default::default(),
        loop_cols: Vec::new(),
        loop_relies: Vec::new(),
        function: function.sig.ident.to_string(),
    };
    rewriter.visit_block_mut(&mut function.block);
    if let Some(every) = options.yield_every {
        YieldInjector {
            krate: &options.krate,
            every,
            in_async: function.sig.asyncness.is_some(),
        }
        .visit_block_mut(&mut function.block);
    }
    // `observe(x)`: tells the driver which bindings' state is measured on purpose.
    for name in options.effects.observe.iter().rev() {
        let marker = quote::format_ident!("__PSYNC_OBSERVED_{}", name);
        function.block.stmts.insert(
            0,
            syn::parse_quote! {
                #[allow(dead_code, non_upper_case_globals)]
                const #marker: () = ();
            },
        );
    }
    // Marks the function for `cargo psync`'s driver (which records facts about its calls), and
    // makes cargo rebuild it when the facts change (`option_env!` is tracked).
    function.block.stmts.insert(
        0,
        syn::parse_quote! {
            #[allow(dead_code)]
            const __PSYNC_GRAPH: ::core::option::Option<&str> =
                ::core::option_env!("PSYNC_FACTS_STAMP");
        },
    );
    function.attrs.retain(|a| !is_psync_attr(a, "graph"));
    schedule::StripHints.visit_block_mut(&mut function.block);
    if let (Some(kv), Some(mut original)) = (&options.snapshot, original) {
        schedule::StripHints.visit_block_mut(&mut original);
        snapshot_region(function, kv, *original, options);
    }
    let mut report = rewriter.report;
    report.unclassified_writes = options.effects.unclassified_writes();
    // Marks reliance on P11a for `cargo psync check`: a note, or an error when the project's
    // `psync.toml` says `consistency = "strict"`.
    let relies = effects::relies_summary(
        (report.regions.iter().map(|r| &r.relies))
            .chain(report.loops.iter().map(|l| &l.relies))
            .flatten(),
    );
    if !relies.is_empty() {
        function.block.stmts.insert(
            0,
            syn::parse_quote! {
                #[allow(dead_code)]
                const __PSYNC_P11A: &str = #relies;
            },
        );
    }
    report
}

/// `snapshot(kv)`: the body runs against a snapshot of `kv`, with its usual rewrite; at the end
/// the snapshot commits if no key it read has changed (`verify/Snapshot.lean`, `guarded_refines`),
/// and otherwise the body runs again as written. So it may have no effect but `kv`'s: the replay
/// would repeat it.
fn snapshot_region(
    function: &mut ItemFn,
    kv: &syn::Ident,
    original: syn::Block,
    options: &Options,
) {
    let name = kv.to_string();
    let other: Vec<String> = original
        .stmts
        .iter()
        .flat_map(|s| effects::of_stmt(s, &options.effects).effects)
        .filter(|e| !matches!(&e.domain, effects::Domain::Service(Some(d)) if *d == name))
        .map(|e| e.describe())
        .collect();
    if !other.is_empty() {
        let msg = format!(
            "psync::graph(snapshot({name})): a failed commit runs the body again, so it may only \
             call `{name}`, but it would {}",
            other.join(", ")
        );
        function.block = syn::parse_quote!({ ::core::compile_error!(#msg) });
        return;
    }
    let (krate, rewritten) = (&options.krate, &function.block);
    let out = match &function.sig.output {
        syn::ReturnType::Default => quote!(()),
        syn::ReturnType::Type(_, t) => quote!(#t),
    };
    function.block = syn::parse_quote!({
        let __psync_snapshot = #krate::snapshot::Snapshot::new(#kv);
        let __psync_out: #out = {
            let #kv = &__psync_snapshot;
            async #rewritten.await
        };
        if __psync_snapshot.commit().await? { __psync_out } else #original
    });
}

/// `yield_every = N`: at the start of every loop body in async code, yield to the executor on
/// every `N`-th iteration. A cooperative executor cannot interrupt a task that does not await;
/// these yields are preemption points the compiler inserts, so a long loop no longer holds
/// back higher-priority tasks. They change timing only, never results.
struct YieldInjector<'a> {
    krate: &'a TokenStream,
    every: u32,
    in_async: bool,
}

impl YieldInjector<'_> {
    fn inject(&self, body: &mut syn::Block) {
        let (krate, every) = (self.krate, self.every);
        body.stmts.insert(
            0,
            syn::parse_quote! {
                if #krate::__private::tick(
                    {
                        static __PSYNC_TICKS: ::core::sync::atomic::AtomicU32 =
                            ::core::sync::atomic::AtomicU32::new(0);
                        &__PSYNC_TICKS
                    },
                    #every,
                ) {
                    #krate::__private::yield_now().await;
                }
            },
        );
    }
}

impl VisitMut for YieldInjector<'_> {
    fn visit_expr_async_mut(&mut self, e: &mut syn::ExprAsync) {
        let outer = std::mem::replace(&mut self.in_async, true);
        syn::visit_mut::visit_expr_async_mut(self, e);
        self.in_async = outer;
    }
    fn visit_expr_closure_mut(&mut self, e: &mut syn::ExprClosure) {
        let outer = std::mem::replace(&mut self.in_async, e.asyncness.is_some());
        syn::visit_mut::visit_expr_closure_mut(self, e);
        self.in_async = outer;
    }
    fn visit_item_mut(&mut self, _: &mut syn::Item) {}
    fn visit_expr_for_loop_mut(&mut self, e: &mut syn::ExprForLoop) {
        syn::visit_mut::visit_expr_for_loop_mut(self, e);
        if self.in_async {
            self.inject(&mut e.body);
        }
    }
    fn visit_expr_while_mut(&mut self, e: &mut syn::ExprWhile) {
        syn::visit_mut::visit_expr_while_mut(self, e);
        if self.in_async {
            self.inject(&mut e.body);
        }
    }
    fn visit_expr_loop_mut(&mut self, e: &mut syn::ExprLoop) {
        syn::visit_mut::visit_expr_loop_mut(self, e);
        if self.in_async {
            self.inject(&mut e.body);
        }
    }
}

/// Collects `let mut` bindings, bindings to `&mut` expressions, and `#[psync::fresh]` bindings
/// anywhere in the function.
struct Declarations<'a>(&'a mut Scope);
impl<'ast> Visit<'ast> for Declarations<'_> {
    fn visit_local(&mut self, local: &'ast Local) {
        let mut ids = Vec::new();
        pat_idents(&local.pat, &mut ids);
        if local.attrs.iter().any(|a| is_psync_attr(a, "fresh"))
            && let ([(id, _)], Some(init)) = (&ids[..], &local.init)
        {
            self.0
                .fresh
                .insert(id.to_string(), (id.clone(), init.expr.to_token_stream()));
            return;
        }
        let handle = local
            .init
            .as_ref()
            .is_some_and(|i| matches!(&*i.expr, Expr::Reference(r) if r.mutability.is_some()));
        for (id, is_mut) in ids {
            if handle {
                self.0.handles.insert(id.to_string());
            } else if is_mut {
                self.0.mutable.insert(id.to_string());
            }
        }
        syn::visit::visit_local(self, local);
    }
    fn visit_pat_ident(&mut self, p: &'ast syn::PatIdent) {
        if p.mutability.is_some() {
            self.0.mutable.insert(p.ident.to_string());
        }
        syn::visit::visit_pat_ident(self, p);
    }
}

/// Human-readable summary of a report (what `explain` prints).
/// The report line for an unchecked overlap on shared services.
fn relies_line(services: &[String]) -> String {
    format!(
        "relies on P11a for {}: no other client may depend on the order of these calls \
         (`snapshot(..)` checks it, `consistency = strict` keeps it)",
        effects::relies_summary(services)
    )
}

/// The report as text: each region's statements, edges and levels, then each loop and what was
/// done with it (the output of `#[psync::graph(explain)]`).
pub fn explain(report: &Report) -> String {
    let mut out = String::new();
    for (r, region) in report.regions.iter().enumerate() {
        out += &format!(
            "  region {r}{}:\n",
            if region.changed { "" } else { " (unchanged)" }
        );
        for (i, n) in region.nodes.iter().enumerate() {
            out += &format!(
                "    n{i}: {}{}{}\n",
                n.label,
                if n.blocks {
                    " [blocks]"
                } else if n.par {
                    " [par]"
                } else if n.awaits {
                    " [await]"
                } else {
                    ""
                },
                if n.effects.is_empty() {
                    String::new()
                } else {
                    format!(" {{{}}}", n.effects.join("; "))
                }
            );
        }
        for (a, b, why) in &region.edges {
            out += &format!("    n{a} -> n{b} ({why})\n");
        }
        for (l, level) in region.levels.iter().enumerate() {
            let chains: Vec<String> = level
                .iter()
                .map(|c| {
                    region.chains[*c]
                        .iter()
                        .map(|n| format!("n{n}"))
                        .collect::<Vec<_>>()
                        .join("->")
                })
                .collect();
            out += &format!("    level {l}: {}\n", chains.join(" || "));
        }
        if !region.relies.is_empty() {
            out += &format!("    {}\n", relies_line(&region.relies));
        }
        if region.runtime_checks > 0 {
            out += &format!(
                "    targets compared at run time: {} pair(s) of chains wait for each other if \
                 their files, URLs or keys overlap\n",
                region.runtime_checks
            );
        }
    }
    for l in &report.loops {
        let what = if l.changed {
            let check = if l.check.is_empty() {
                String::new()
            } else {
                format!("; per-item targets {}", l.check)
            };
            let stream = if l.stream.is_empty() {
                String::new()
            } else {
                format!("; {}", l.stream)
            };
            format!(
                "prefetch [{}], {} at a time{check}{stream}",
                l.prefetched.join(", "),
                l.bound
            )
        } else {
            l.reason.clone()
        };
        out += &format!("  loop `{}`: {what}\n", l.label);
        if !l.relies.is_empty() {
            out += &format!("    {}\n", relies_line(&l.relies));
        }
    }
    let mut unclassified: Vec<String> = Vec::new();
    for region in &report.regions {
        for (_, call) in &region.unclassified {
            if !unclassified.contains(call) {
                unclassified.push(call.clone());
            }
        }
    }
    if !unclassified.is_empty() {
        let how = if report.unclassified_writes {
            "ordered writes to anything"
        } else {
            "assumed to read: `guess`"
        };
        let shown: Vec<String> = unclassified
            .iter()
            .map(|call| match suggestion(call) {
                Some(kind) => format!("{call} (looks like a {kind})"),
                None => call.clone(),
            })
            .collect();
        out += &format!("  unclassified ({how}): {}\n", shown.join(", "));
        if report.unclassified_writes && unclassified.iter().any(|c| suggestion(c).is_some()) {
            out += "  to declare one: `\"Type::method\" = \"read\"` under `[spec]` in psync.toml, \
                    or `#[psync::spec(read)]` at its first use\n";
        }
    }
    for b in &report.barriers {
        out += &format!("  barrier: {b}\n");
    }
    out
}

/// What an unclassified call's name suggests: the verb of the first of its `.`-separated methods
/// that has one.
fn suggestion(call: &str) -> Option<&'static str> {
    call.split('.').find_map(|name| {
        effects::verb_of(name).map(|v| match v {
            effects::Verb::Read => "read",
            effects::Verb::Write => "write",
            effects::Verb::Ordered => "ordered write",
        })
    })
}

/// `#[psync::observed]`: the item unchanged, and a marker `const __PSYNC_OBSERVED_<NAME>` beside
/// it for `cargo psync`'s driver. The item's tokens are not parsed (inside `thread_local!` they
/// hold the standard library's internal macros): its name is the identifier after `static` or
/// `const` (and `mut`).
pub fn observed(item: TokenStream) -> syn::Result<TokenStream> {
    use proc_macro2::TokenTree;
    let tokens: Vec<TokenTree> = item.clone().into_iter().collect();
    let name = tokens
        .iter()
        .enumerate()
        .find_map(|(i, t)| match t {
            TokenTree::Ident(k) if k == "static" || k == "const" => {
                tokens[i + 1..].iter().find_map(|t| match t {
                    TokenTree::Ident(n) if n != "mut" => Some(n.clone()),
                    _ => None,
                })
            }
            _ => None,
        })
        .ok_or_else(|| {
            syn::Error::new(
                proc_macro2::Span::call_site(),
                "#[psync::observed] goes on a `static` (or one inside `thread_local!`)",
            )
        })?;
    let marker = quote::format_ident!("__PSYNC_OBSERVED_{}", name);
    Ok(quote! {
        #item
        #[doc(hidden)]
        #[allow(dead_code, non_upper_case_globals)]
        const #marker: () = ();
    })
}

#[cfg(test)]
mod tests {
    /// The dependence edges of the function's first region, as `(from, to, why)`.
    fn edges_of(mut f: syn::ItemFn) -> Vec<(usize, usize, String)> {
        transform_fn(&mut f, &Options::default()).regions[0]
            .edges
            .clone()
    }

    fn edge(edges: &[(usize, usize, String)], from: usize, to: usize) -> Option<&str> {
        edges
            .iter()
            .find(|(a, b, _)| (*a, *b) == (from, to))
            .map(|(.., why)| why.as_str())
    }

    /// A format string's implicit arguments are reads: `println!("{n}")` waits for `n += 1`.
    #[test]
    fn a_format_capture_waits_for_the_write() {
        let e = edges_of(syn::parse_quote! {
            async fn f(api: &Api) -> Result<(), E> {
                let mut n: u32 = 0;
                let a = api.get_a().await?;
                n += 1;
                let b = api.get_b().await?;
                println!("{n}");
                Ok(())
            }
        });
        assert_eq!(edge(&e, 2, 4), Some("writes `n`"), "{e:?}");
    }

    /// Width and precision parameters are reads too, also where nothing else orders the two
    /// statements (`format!` writes no output). Mutant: the old scan read `v` and not `w`, and the
    /// two statements overlapped.
    #[test]
    fn a_width_parameter_waits_for_the_write() {
        let e = edges_of(syn::parse_quote! {
            async fn f(api: &Api, v: u32) -> Result<(), E> {
                let mut w = 0usize;
                let a = api.get_a().await?;
                w = a.len();
                let b = api.get_b().await?;
                let s = format!("{v:w$}");
                Ok(())
            }
        });
        assert_eq!(edge(&e, 2, 4), Some("writes `w`"), "{e:?}");
    }

    /// A value passed whole to a call may be moved: a borrow of it elsewhere keeps its order
    /// (iggy's connectors runtime). Mutant: a move counted as a read, the two overlapped, and the
    /// borrow checker rejected the generated code.
    #[test]
    fn a_move_waits_for_a_borrow() {
        let e = edges_of(syn::parse_quote! {
            async fn run(api: &Api) -> Result<(), E> {
                let config_path = std::env::var("X").unwrap_or_else(|_| String::new());
                println!("loading configuration from: {config_path}...");
                let config = Provider::config_provider(config_path).load_config().await.expect("x");
                let s = api.get_s().await?;
                Ok(())
            }
        });
        assert_eq!(edge(&e, 1, 2), Some("moves `config_path`"), "{e:?}");
        // Two moves (or copies) of one value need no order between them.
        let e = edges_of(syn::parse_quote! {
            async fn f(api: &Api, id: u64) -> Result<(), E> {
                let a = api.get_a(id).await?;
                let b = api.get_b(id).await?;
                Ok(())
            }
        });
        assert!(e.is_empty(), "{e:?}");
    }

    /// A call inside a macro's arguments has its effect: `format!` reading a file waits for the
    /// write of that file, and so does a `vec!` element. Mutant: macro arguments were not looked
    /// at, and both overlapped.
    #[test]
    fn calls_in_macro_arguments_have_their_effects() {
        let e = edges_of(syn::parse_quote! {
            async fn f(api: &Api) -> Result<(), E> {
                let w = tokio::fs::write("a", "x").await?;
                let a = api.get_a().await?;
                let s = format!("{}", std::fs::read_to_string("a").unwrap());
                let b = api.get_b().await?;
                Ok(())
            }
        });
        assert!(
            edge(&e, 0, 2).is_some_and(|why| why.starts_with("write file")),
            "{e:?}"
        );
        let e = edges_of(syn::parse_quote! {
            async fn f(api: &Api) -> Result<(), E> {
                let a = api.get_a(vec![std::fs::remove_file("a")]).await?;
                let b = api.get_b(std::fs::read("a")).await?;
                Ok(())
            }
        });
        assert!(
            edge(&e, 0, 1).is_some_and(|why| why.contains("remove_file")),
            "{e:?}"
        );
    }

    /// With the compiler's facts, two writes through two API types of external resources stay in
    /// order (they may reach one server: loco's `check_db` through sea_orm and `check_queue`
    /// through sqlx); a write of standard output does not order against them; and a library's
    /// opacity marker orders nothing (DataFusion's `refresh`: `library:futures_util` against
    /// `self.factory`). Mutant: the old rule, two typed services alias only if equal, overlaps
    /// the two checks.
    #[cfg(feature = "cli")]
    #[test]
    fn typed_services_with_facts_order_by_class() {
        let edges = |first: &str, first_fact: &str, second: &str, second_fact: &str| {
            let src = format!(
                "async fn f(db: &Db, q: &Queue) -> Result<(), E> {{\n    let a = {first};\n    \
                 let b = {second};\n    Ok(())\n}}"
            );
            let f: syn::ItemFn = syn::parse_str(&src).unwrap();
            let text =
                format!("t.rs:2:13\t{first_fact}\nt.rs:3:13\tcheck_queue\t0\t0\t{second_fact}\n");
            crate::facts::use_facts(Some((crate::facts::FactTable::parse(&text), "t.rs".into())));
            let e = edges_of(f);
            crate::facts::use_facts(None);
            e
        };
        let (db, queue) = ("check_db(db).await", "check_queue(q).await");
        let db_fact =
            "check_db\t0\t0\tsvc:<sea_orm::DatabaseConnection as ConnectionTrait>\x1fw\x1f";
        let e = edges(
            db,
            db_fact,
            queue,
            "svc:sqlx::query::Query::<'q, DB, A>\x1fw\x1f",
        );
        assert!(edge(&e, 0, 1).is_some_and(|w| w.contains("sqlx")), "{e:?}");
        let e = edges(db, db_fact, queue, "output\x1fw\x1f");
        assert!(edge(&e, 0, 1).is_none(), "{e:?}");
        // `load`'s fact is only the marker; `self.factory.create` writes by its verb.
        let marker = "load\t0\t0\tsvc:library:futures_util\x1fr\x1f";
        let factory = r#"self.factory.create("t").await"#;
        let e = edges("load(db).await", marker, factory, "");
        assert!(edge(&e, 0, 1).is_none(), "{e:?}");
    }

    /// An unknown macro given only literals takes the compiler's fact for its invocation (what
    /// its expansion's calls do): `note!` writes `log.txt`, so it orders a read of `log.txt` and
    /// not a read of a service. An opaque fact, or an argument that is not a literal, keeps it an
    /// unknown write. Mutant: without the fact, every case is "its arguments are not seen".
    #[cfg(feature = "cli")]
    #[test]
    fn an_unknown_macro_takes_the_compilers_fact() {
        // `note!` is at line 3, column 5.
        let edges_with = |second: &str, arg: &str, opaque: u8, panics: u8, effects: &str| {
            let src = format!(
                "async fn f(api: &Api) -> Result<(), E> {{\n    let a = api.get_a().await?;\n    \
                 note!({arg});\n    {second}\n    Ok(())\n}}"
            );
            let f: syn::ItemFn = syn::parse_str(&src).unwrap();
            let text = format!("t.rs:3:5\tnote!\t{panics}\t{opaque}\t{effects}\n");
            crate::facts::use_facts(Some((crate::facts::FactTable::parse(&text), "t.rs".into())));
            let e = edges_of(f);
            crate::facts::use_facts(None);
            e
        };
        let edges = |second: &str, arg: &str, opaque: u8| {
            edges_with(second, arg, opaque, 0, "fs\x1fw\x1flog.txt")
        };
        let service = "let b = api.get_b().await?;";
        let file = r#"let b = tokio::fs::read_to_string("log.txt").await?;"#;
        let unseen =
            |why: Option<&str>| why.is_some_and(|w| w.contains("its arguments are not seen"));
        let e = edges(service, r#""hello {a}""#, 0);
        assert!(edge(&e, 1, 2).is_none(), "{e:?}");
        let e = edges(file, r#""hello {a}""#, 0);
        assert!(
            edge(&e, 1, 2).is_some_and(|w| w.contains("log.txt")),
            "{e:?}"
        );
        // The format string reads `a`.
        assert!(edge(&e, 0, 1).is_some(), "{e:?}");
        assert!(unseen(edge(&edges(service, r#""hello""#, 1), 1, 2)));
        assert!(unseen(edge(&edges(service, "a", 0), 1, 2)));
        // An expansion that may panic is an exit: a write after it waits for it. Mutant: the
        // fact's panic dropped, and the write ran beside the macro.
        let write = r#"tokio::fs::write("out.txt", "x").await?;"#;
        let e = edges_with(write, r#""hello""#, 0, 0, "");
        assert!(edge(&e, 1, 2).is_none(), "{e:?}");
        let e = edges_with(write, r#""hello""#, 0, 1, "");
        assert!(edge(&e, 1, 2).is_some_and(|w| w.contains("exit")), "{e:?}");
    }

    /// A macro psync does not know may do anything: it keeps its order. Mutant: unknown macros
    /// had no effect, and `my_effect!` overlapped the calls after it.
    #[test]
    fn an_unknown_macro_keeps_its_order() {
        let e = edges_of(syn::parse_quote! {
            async fn f(api: &Api) -> Result<(), E> {
                let a = api.get_a().await?;
                my_effect!(a);
                let b = api.get_b().await?;
                Ok(())
            }
        });
        assert!(
            edge(&e, 1, 2)
                .is_some_and(|why| why.contains("my_effect!: its arguments are not seen")),
            "{e:?}"
        );
        // A known macro whose arguments do not parse is the same.
        let e = edges_of(syn::parse_quote! {
            async fn f(api: &Api) -> Result<(), E> {
                let a = api.get_a().await?;
                info!(a b c);
                let b = api.get_b().await?;
                Ok(())
            }
        });
        assert!(edge(&e, 1, 2).is_some(), "{e:?}");
        // Log's and tracing's keys and sigils are stripped, and the values read.
        let e = edges_of(syn::parse_quote! {
            async fn f(api: &Api) -> Result<(), E> {
                let a = api.get_a().await?;
                tracing::info!(target: "t", user = %a.name, ?a, "got {}", a.id);
                let b = api.get_b().await?;
                Ok(())
            }
        });
        assert!(edge(&e, 1, 2).is_none(), "{e:?}");
    }

    /// The code carries the plan it was generated from, and names each statement of the region
    /// where it runs, for `cargo psync check` to compare the two.
    #[test]
    fn generated_code_embeds_its_plan_and_names_its_statements() {
        let mut f: syn::ItemFn = syn::parse_quote! {
            async fn f(api: &Api) -> Result<(), E> {
                let x = api.get_a().await?;
                let y = api.get_b().await?;
                let z = api.get_c(&x).await?;
                Ok(())
            }
        };
        transform_fn(&mut f, &Options::default());
        let code = quote::ToTokens::to_token_stream(&f).to_string();
        // One level: `x` then `z` in one chain, `y` in another.
        assert!(
            code.contains(r#"const __PSYNC_PLAN_1 : & str = "0,2|1 gates " ;"#),
            "{code}"
        );
        // Each statement is named once, inside the job that runs it, in the chain's order.
        let marks: Vec<&str> = code
            .match_indices("stmt_at :: < 1 , ")
            .map(|(i, m)| &code[i + m.len()..i + m.len() + 1])
            .collect();
        assert_eq!(marks, ["0", "2", "1"], "{code}");
    }
    /// The certificate is never more lenient than psync: every edge psync draws is a conflict
    /// between the two nodes' places, so `verify/Cert.lean` can only reject what psync accepted,
    /// not accept what psync would not. Checked over every annotated function of the graph
    /// tests, the driver fixture and `graph_suite`.
    /// Synchronous code (Phase II): a blocking call is classified by its verb as an awaited one is,
    /// so a delete and a get of one name keep their order; a receiver bound inside a statement is
    /// that statement's own, so two downloads over their own sockets do not conflict.
    #[test]
    fn synchronous_calls_have_effects() {
        let r = report(
            Options::default(),
            syn::parse_quote! {
                fn recreate(client: &Client, name: &str) -> Result<u32, E> {
                    #[psync::par]
                    client.delete(name)?;
                    #[psync::par]
                    let v = client.get(name)?;
                    Ok(v)
                }
            },
        );
        assert!(
            edges(&r).iter().any(|e| e.contains("delete")),
            "{:?}",
            edges(&r)
        );
        assert!(!r.regions[0].changed);
        let r = report(
            Options::default(),
            syn::parse_quote! {
                fn two(addr: Addr) -> std::io::Result<usize> {
                    let a = { let mut s = TcpStream::connect(addr)?; s.read_to_end(&mut v1)? };
                    let b = { let mut s = TcpStream::connect(addr)?; s.read_to_end(&mut v2)? };
                    Ok(a + b)
                }
            },
        );
        assert!(edges(&r).is_empty(), "{:?}", edges(&r));
        assert!(r.regions[0].changed);
    }

    /// Every option in `OPTIONS` parses from its example, and an unknown one is refused with a
    /// message that lists them all.
    #[test]
    fn every_listed_option_parses() {
        for (name, _, _, example) in super::OPTIONS {
            let attr: proc_macro2::TokenStream = example.parse().expect("tokens");
            if let Err(e) = Options::parse(attr) {
                panic!("`{name}` ({example}): {e}");
            }
        }
        let e = Options::parse(quote::quote!(nonsense)).expect_err("refused");
        for (_, _, shown, _) in super::OPTIONS {
            assert!(e.to_string().contains(&format!("`{shown}`")), "{e}");
        }
    }

    /// rustic's `diff`: `let path2 = path2.unwrap_or(path1);` sits between the two lookups and feeds
    /// the second. `unwrap_or` was unclassified, so the statement was its own chain and delayed
    /// the second lookup by a level; with pure arguments it is pure.
    #[test]
    fn cheap_statements_do_not_delay_waits() {
        let mut f: ItemFn = syn::parse_quote! {
            fn diff(repo: &Repo, path1: Option<&str>, path2: Option<&str>) -> Result<()> {
                let snaps = repo.get_snapshots(&[1, 2])?;
                let snap1 = &snaps[0];
                let snap2 = &snaps[1];
                let path1 = path1.unwrap_or("");
                let path2 = path2.unwrap_or(path1);
                info!("{path1} {path2}");
                #[psync::par]
                let node1 = repo.node(snap1, path1)?;
                #[psync::par]
                let node2 = repo.node(snap2, path2)?;
                show(node1, node2)
            }
        };
        // `repo.node` has no verb: the function says its calls read.
        let report = transform_fn(&mut f, &Options::parse(quote!(calls = read)).unwrap());
        let r = &report.regions[0];
        let level_of = |name: &str| {
            let n = r
                .nodes
                .iter()
                .position(|n| n.label.starts_with(name))
                .unwrap();
            let c = r.chains.iter().position(|c| c.contains(&n)).unwrap();
            r.levels.iter().position(|l| l.contains(&c)).unwrap()
        };
        assert_eq!(level_of("node1"), level_of("node2"), "{:?}", r.levels);
    }

    /// tauri-bundler's `prepare_tools`: three cached downloads, with path joins and a choice
    /// between two string literals in between. Those bindings are pure, and a node whose edges all
    /// come from one chain joins that chain, so the three downloads start together.
    #[test]
    fn path_joins_and_pure_ifs_do_not_delay_downloads() {
        let mut f: ItemFn = syn::parse_quote! {
            fn prepare_tools(tools_path: &Path, arch: &str) -> Result<PathBuf> {
                let apprun = tools_path.join(format!("AppRun-{arch}"));
                #[psync::par]
                #[psync::independent]
                if !apprun.exists() {
                    let data = download("apprun")?;
                    write_and_make_executable(&apprun, &data)?;
                }
                let linuxdeploy_arch = if arch == "i686" { "i386" } else { arch };
                let linuxdeploy = tools_path.join(format!("linuxdeploy-{linuxdeploy_arch}"));
                #[psync::par]
                #[psync::independent]
                #[psync::speculate]
                if !linuxdeploy.exists() {
                    let data = download(&format!("linuxdeploy-{linuxdeploy_arch}"))?;
                    write_and_make_executable(&linuxdeploy, &data)?;
                }
                Ok(linuxdeploy)
            }
        };
        let report = transform_fn(&mut f, &Options::default());
        let r = &report.regions[0];
        let downloads: Vec<usize> = (0..r.nodes.len())
            .filter(|&n| r.nodes[n].label.contains("psync :: par"))
            .map(|n| {
                let c = r.chains.iter().position(|c| c.contains(&n)).unwrap();
                r.levels.iter().position(|l| l.contains(&c)).unwrap()
            })
            .collect();
        assert_eq!(downloads, [0, 0], "{:?}", r.levels);
    }

    /// `p.exists()` reads the file system at `p`: in synchronous code it must not overlap a write
    /// to `p` (it was a read of a service named `p`, which no file write conflicts with).
    #[test]
    fn path_exists_reads_the_file_system() {
        let mut f: ItemFn = syn::parse_quote! {
            fn f(p: &Path) -> std::io::Result<bool> {
                #[psync::par]
                let there = p.exists();
                #[psync::par]
                std::fs::write(p, "x")?;
                Ok(there)
            }
        };
        let report = transform_fn(&mut f, &Options::default());
        let r = &report.regions[0];
        assert!(
            r.edges.iter().any(|(a, b, _)| (*a, *b) == (0, 1)),
            "{:?}",
            r.levels
        );
    }

    /// `let a = dir.join("a.json")`: a write to `&a` is a write to the file `dir/a.json`, which a
    /// write to `dir/b-{x}` does not touch. A name that may be absolute (`/a`, a hole first, `C:`)
    /// or a base that may change (`mut`) leaves the target unknown.
    #[test]
    fn owned_files_compares_even_literal_paths_at_run_time() {
        // (chains, run-time checks) under the given options; two chains run side by side.
        let plan = |options: &Options| {
            let mut f: ItemFn = syn::parse_quote! {
                fn f() -> std::io::Result<()> {
                    #[psync::par]
                    let old = std::fs::read_to_string("current.json")?;
                    #[psync::par]
                    std::fs::write("data/v2.json", fetch()?)?;
                    Ok(())
                }
            };
            let report = transform_fn(&mut f, options);
            let r = &report.regions[0];
            (r.chains.len(), r.runtime_checks)
        };
        // By text the two paths differ: side by side, nothing checked.
        let mut text = Options {
            owned_files: false,
            ..Options::default()
        };
        text.effects.speculate = true;
        assert_eq!(plan(&text), (2, 0));
        // `current.json` may be a symlink to `data/v2.json`: still side by side, but gated.
        let owned = Options {
            owned_files: true,
            ..text
        };
        assert_eq!(plan(&owned), (2, 1));
        // A directory and a file in it overlap by their text: an edge, not a gate that always
        // waits. Text that differs is compared by identity.
        let mut f: ItemFn = syn::parse_quote! {
            async fn f() -> std::io::Result<()> {
                tokio::fs::remove_dir_all("out").await?;
                let a = tokio::fs::read("out/a.txt").await?;
                let b = tokio::fs::read("cfg.toml").await?;
                Ok(())
            }
        };
        let report = transform_fn(&mut f, &owned);
        let r = &report.regions[0];
        assert!(
            r.edges.iter().any(|e| (e.0, e.1) == (0, 1)),
            "{:?}",
            r.edges
        );
        assert_eq!(r.runtime_checks, 1);
    }

    #[test]
    fn joined_paths_name_their_files() {
        // The levels of the two `par` statements, and the region's run-time checks.
        fn levels(b: syn::Stmt, base_mut: bool) -> (Vec<usize>, usize) {
            let first: syn::Stmt = if base_mut {
                syn::parse_quote!(let mut dir = root.to_path_buf();)
            } else {
                syn::parse_quote!(let dir = root;)
            };
            let mut f: ItemFn = syn::parse_quote! {
                fn f(root: &Path, x: &str) -> std::io::Result<()> {
                    #first
                    let a = dir.join("a.json");
                    #b
                    #[psync::par]
                    if !a.exists() {
                        std::fs::write(&a, fetch("a")?)?;
                    }
                    #[psync::par]
                    #[psync::speculate]
                    if !b.exists() {
                        std::fs::write(&b, fetch("b")?)?;
                    }
                    Ok(())
                }
            };
            let text = Options {
                owned_files: false,
                ..Options::default()
            };
            let report = transform_fn(&mut f, &text);
            let r = &report.regions[0];
            let levels = (0..r.nodes.len())
                .filter(|&n| r.nodes[n].label.contains("psync :: par"))
                .map(|n| {
                    let c = r.chains.iter().position(|c| c.contains(&n)).unwrap();
                    r.levels.iter().position(|l| l.contains(&c)).unwrap()
                })
                .collect();
            (levels, r.runtime_checks)
        }
        let apart: syn::Stmt = syn::parse_quote!(let b = dir.join(format!("b-{x}")););
        // Side by side with nothing to check at run time: the tokens show the files differ.
        let together = |(l, checks): (Vec<usize>, usize)| l[0] == l[1] && checks == 0;
        assert!(together(levels(apart.clone(), false)));
        assert!(!together(levels(apart, true)), "a `mut` base");
        for b in [
            syn::parse_quote!(let b = dir.join("a.json");),
            syn::parse_quote!(let b = dir.join(format!("{x}"));),
            syn::parse_quote!(let b = dir.join("/b");),
            syn::parse_quote!(let b = dir.join("C:b");),
            syn::parse_quote!(let mut b = dir.join("b");),
        ] {
            let shown = quote::quote!(#b).to_string();
            assert!(!together(levels(b, false)), "{shown}");
        }
        // `format!("{x}")` may be `a.json`: the two run side by side only behind a check of the
        // paths when the function runs.
        let (l, checks) = levels(syn::parse_quote!(let b = dir.join(format!("{x}"));), false);
        assert_eq!((l[0] == l[1], checks), (true, 1));
    }

    /// `handle.join()` waits for a thread: unlike `path.join(name)`, it is not a pure value.
    #[test]
    fn thread_join_is_not_pure() {
        let e: syn::Expr = syn::parse_quote!(handle.join());
        assert!(!classify::is_pure(&e));
        let e: syn::Expr = syn::parse_quote!(dir.join("a"));
        assert!(classify::is_pure(&e));
        let e: syn::Expr = syn::parse_quote!(if a == 1 { "x" } else { b });
        assert!(classify::is_pure(&e));
        let e: syn::Expr = syn::parse_quote!(if a == 1 { f() } else { b });
        assert!(!classify::is_pure(&e));
    }

    /// A loop body may end in an await without `;` (`api.put(x).await`, as in DataFusion's join
    /// fuzz tests and greptimedb's `wait_datanodes_alive`): the generated code was invalid and the
    /// macro panicked. Found by `psync-scan` over the audit corpus.
    #[test]
    fn loop_bodies_ending_in_an_await_without_semicolon() {
        for f in [
            syn::parse_quote! {
                async fn each(api: &Api, xs: Vec<u32>) {
                    for x in xs {
                        api.put(x).await
                    }
                }
            },
            syn::parse_quote! {
                async fn poll(api: &Api) {
                    for _ in 0..100 {
                        let n = api.count().await.unwrap();
                        if n == 3 {
                            return;
                        }
                        tokio::time::sleep(D).await
                    }
                }
            },
        ] {
            let mut f: ItemFn = f;
            transform_fn(&mut f, &Options::default());
        }
    }

    /// `let x: u32 = ..` inside a statement binds `x`; it does not write `u32` (a false edge
    /// between every two statements with such an annotation).
    #[test]
    fn annotated_bindings_are_not_assignments() {
        let r = report(
            Options::default(),
            syn::parse_quote! {
                async fn f(api: &Api) -> u32 {
                    let a = { let x: u32 = api.get_one().await; x };
                    let b = { let y: u32 = api.get_two().await; y };
                    a + b
                }
            },
        );
        assert!(edges(&r).is_empty(), "{:?}", edges(&r));
        assert!(r.regions[0].changed);
    }

    #[test]
    fn certificates_cover_every_edge() {
        use proc_macro2::TokenTree;
        // As `overlap` in `verify/Cert.lean`: agree until one ends, or first differ at a hole.
        let overlap = |p: &Vec<String>, q: &Vec<String>| {
            p.iter()
                .zip(q)
                .find(|(a, b)| a != b)
                .is_none_or(|(a, b)| a.starts_with("$hole:") || b.starts_with("$hole:"))
        };
        let touches = |ws: &[Vec<String>], others: &[Vec<String>]| {
            ws.iter().any(|w| others.iter().any(|o| overlap(w, o)))
        };
        let conflict = |a: &CertNode, b: &CertNode| {
            let b_all: Vec<Vec<String>> = b.reads.iter().chain(&b.writes).cloned().collect();
            touches(&a.writes, &b_all) || touches(&b.writes, &a.reads)
        };
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
        let mut files = vec![
            format!("{root}/tests/graph.rs"),
            format!("{root}/tests/sync.rs"),
            format!("{root}/psync-check/tests/fixtures/hidden/app/src/lib.rs"),
        ];
        for f in std::fs::read_dir(format!("{root}/examples/graph_suite")).unwrap() {
            files.push(f.unwrap().path().display().to_string());
        }
        let is_graph = |attrs: &[syn::Attribute]| {
            attrs
                .iter()
                .any(|a| a.path().segments.last().is_some_and(|s| s.ident == "graph"))
        };
        let (mut functions, mut checked) = (0, 0);
        for file in files {
            let parsed = syn::parse_file(&std::fs::read_to_string(&file).unwrap()).unwrap();
            let mut fns: Vec<(Options, ItemFn)> = Vec::new();
            let opts = |attrs: &[syn::Attribute]| match attrs
                .iter()
                .find(|a| a.path().segments.last().is_some_and(|s| s.ident == "graph"))
                .map(|a| &a.meta)
            {
                Some(syn::Meta::List(l)) => Options::parse(l.tokens.clone()).unwrap(),
                _ => Options::default(),
            };
            for item in &parsed.items {
                match item {
                    syn::Item::Fn(f) if is_graph(&f.attrs) => fns.push((opts(&f.attrs), f.clone())),
                    syn::Item::Macro(m) if m.mac.path.is_ident("example") => {
                        let tts: Vec<TokenTree> = m.mac.tokens.clone().into_iter().collect();
                        let at = tts.windows(2).position(|w| {
                            matches!((&w[0], &w[1]), (TokenTree::Ident(a), TokenTree::Ident(f)) if a == "async" && f == "fn")
                        });
                        let options = tts
                            .windows(3)
                            .find_map(|w| match (&w[0], &w[2]) {
                                (TokenTree::Ident(i), TokenTree::Group(g)) if i == "options" => {
                                    Some(Options::parse(g.stream()).unwrap())
                                }
                                _ => None,
                            })
                            .unwrap_or_default();
                        if let Some(at) = at {
                            let body: TokenStream = tts[at..].iter().cloned().collect();
                            fns.push((options, syn::parse2(body).unwrap()));
                        }
                    }
                    _ => {}
                }
            }
            for (options, f) in fns {
                functions += 1;
                // Under its own options, and under the defaults (which keep more edges).
                let runs = [report(options, f.clone()), report(Options::default(), f)];
                for region in runs.iter().flat_map(|r| &r.regions) {
                    for (i, j, why) in &region.edges {
                        checked += 1;
                        assert!(
                            conflict(&region.cert[*i], &region.cert[*j]),
                            "{file}: edge n{i} -> n{j} ({why}) has no conflict in the certificate"
                        );
                    }
                }
            }
        }
        assert!(
            functions > 40 && checked > 120,
            "{functions} functions, {checked} edges"
        );
    }

    use super::*;

    fn report(options: Options, f: ItemFn) -> Report {
        let mut f = f;
        transform_fn(&mut f, &options)
    }

    fn resync() -> Options {
        Options::parse(quote!(baseline = resync)).expect("baseline parses")
    }

    #[test]
    fn baseline_option_parses_and_rejects_unknown_tools() {
        assert_eq!(resync().baseline, Some(Baseline::Resync));
        assert_eq!(Options::default().baseline, None);
        assert!(Options::parse(quote!(baseline = haxl)).is_err());
    }

    #[test]
    fn baseline_keeps_loops_as_written() {
        let f: ItemFn = syn::parse_quote! {
            async fn sizes(client: &Client, keys: &[String]) -> Result<Vec<u64>, E> {
                let mut out = Vec::new();
                for key in keys {
                    out.push(client.size(key).await?);
                }
                Ok(out)
            }
        };
        assert!(!report(Options::default(), f.clone()).loops.is_empty());
        assert!(report(resync(), f).loops.is_empty());
    }

    #[test]
    fn baseline_orders_writes_per_environment() {
        let f: ItemFn = syn::parse_quote! {
            async fn save(a: &[u8]) -> std::io::Result<Vec<u8>> {
                tokio::fs::write("a.json", a).await?;
                let b = tokio::fs::read("b.json").await?;
                Ok(b)
            }
        };
        // A write and a read of different files overlap under psync (a read may run ahead of
        // the write's `?`); one "file system" orders them.
        assert!(
            report(Options::default(), f.clone())
                .regions
                .iter()
                .any(|r| r.changed)
        );
        assert!(!report(resync(), f).regions.iter().any(|r| r.changed));
    }

    #[test]
    fn baseline_moves_nothing_across_a_loop() {
        // zed's `fetch_extensions_from_blob_store`: the database read needs nothing from the loop,
        // but starting it earlier means moving it above the loop.
        let f: ItemFn = syn::parse_quote! {
            async fn fetch(store: &Store, db: &Db) -> Result<Vec<String>, E> {
                let keys = store.list().await?;
                let mut manifests = Vec::new();
                for key in keys {
                    manifests.push(store.get(&key).await?);
                }
                let known = db.known().await?;
                Ok(filter(manifests, known))
            }
        };
        // psync's default orders the read after the loop too (an unknown write against the
        // loop's reads of `store`). It used to join `Vec::new()` with `store.list()`, which gains
        // nothing: a chain that never waits runs to completion on its first poll.
        assert!(
            !report(Options::default(), f.clone())
                .regions
                .iter()
                .any(|r| r.changed)
        );
        assert!(!report(resync(), f).regions.iter().any(|r| r.changed));
    }

    fn edges(r: &Report) -> Vec<String> {
        r.regions
            .iter()
            .flat_map(|g| g.edges.iter().map(|e| e.2.clone()))
            .collect()
    }

    #[test]
    fn clock_and_tail_loop_barriers_report_their_lines() {
        // A clock read splits the awaits around it; it is reported although it does not await.
        let r = report(
            Options::default(),
            syn::parse_quote! {
                async fn f(api: &Api) -> u64 {
                    let a = api.get_a().await;
                    let t = Instant::now();
                    let b = api.get_b().await;
                    a + b
                }
            },
        );
        assert!(
            r.barriers.iter().any(|b| b.contains("reads the clock")),
            "{:?}",
            r.barriers
        );
        // A prefetched loop that is the block's value is reported as a loop, not as a barrier
        // at a line its generated tokens do not have.
        let r = report(
            Options::default(),
            syn::parse_quote! {
                async fn g(api: &Api, ids: &[u64], out: &mut Vec<u64>) {
                    let first = api.get_first().await;
                    out.push(first);
                    for id in ids {
                        let v = api.fetch(*id).await;
                        out.push(v);
                    }
                }
            },
        );
        assert!(
            r.loops[0].changed && r.barriers.is_empty(),
            "{:?}",
            r.barriers
        );
    }

    #[test]
    fn awaiting_macros_are_barriers() {
        // `select!` awaits `put_object` with no `.await` in sight. Before, the statement was an
        // ordinary one with no effects, and ran beside the `get_object` of the key it writes.
        let r = report(
            Options::default(),
            syn::parse_quote! {
                async fn f(store: &Store, key: &str) -> Result<Obj, E> {
                    let done = tokio::select! {
                        r = store.put_object(key) => r,
                        _ = tokio::time::sleep(T) => Err(Timeout),
                    };
                    let obj = store.get_object(key).await?;
                    let other = store.get_other(key).await?;
                    Ok(obj)
                }
            },
        );
        assert!(
            r.barriers.iter().any(|b| b.contains("`select!` awaits")),
            "{:?}",
            r.barriers
        );
        // Only the two reads after it are a region; the `select!` is not in it.
        assert!(
            r.regions
                .iter()
                .all(|g| g.nodes.iter().all(|n| !n.label.contains("select")))
        );
        // In a loop body its effects are unknown writes, so the loop is not prefetched.
        let r = report(
            Options::default(),
            syn::parse_quote! {
                async fn g(store: &Store, keys: &[Key]) {
                    for k in keys {
                        let v = store.get_object(k).await;
                        futures::join!(store.put_object(k, v), log.append(k));
                    }
                }
            },
        );
        assert!(!r.loops[0].changed, "{:?}", r.loops[0]);
    }

    #[test]
    fn unchecked_overlap_on_a_service_is_reported_and_strict_keeps_its_order() {
        let body: ItemFn = syn::parse_quote! {
            async fn f(kv: &Kv) -> u64 {
                let a = kv.get("a").await;
                let b = kv.get("b").await;
                let c = helpers::inspect("c").await;
                let d = helpers::inspect("d").await;
                a + b + c + d
            }
        };
        let run = |attr| report(Options::parse(attr).unwrap(), body.clone());
        // Two reads of `kv`, and two free-function reads (unnamed services), all at once. An
        // unnamed service may be `kv`: every pair with one in it counts.
        let r = run(quote!(calls = read));
        assert_eq!(r.regions[0].levels.len(), 1);
        assert!(
            explain(&r)
                .contains("relies on P11a for `kv`, unnamed services (5 pair(s)): no other client"),
            "{}",
            explain(&r)
        );
        // `consistency = strict` keeps every service call in order, also those declared
        // `independent`: nothing is left to rely on P11a.
        for attr in [
            quote!(calls = read, consistency = strict),
            quote!(calls = independent, consistency = strict),
        ] {
            let r = run(attr);
            assert_eq!(r.regions[0].levels.len(), 4, "{}", explain(&r));
            assert!(r.regions[0].relies.is_empty());
        }
        // `snapshot(kv)` checks `kv`; the free functions still rely on it.
        let r = run(quote!(calls = read, snapshot(kv)));
        assert_eq!(
            effects::relies_summary(&r.regions[0].relies),
            "unnamed services (1 pair(s))"
        );
    }

    #[test]
    fn calls_marks_the_whole_function() {
        // n0 may exit; n1 and n2 say nothing; n3 and n4 write one key of one service.
        let has = |attr: proc_macro2::TokenStream| {
            let r = report(
                Options::parse(attr).unwrap(),
                syn::parse_quote! {
                    async fn f(api: &Api) -> Result<(), E> {
                        let a = api.first().await?;
                        api.zorp(1).await;
                        api.blit(2).await;
                        self.db.put("k", 1).await;
                        self.db.put("k", 2).await;
                        Ok(())
                    }
                },
            );
            let e: Vec<(usize, usize)> = r.regions[0].edges.iter().map(|e| (e.0, e.1)).collect();
            move |i: usize, j: usize| e.contains(&(i, j))
        };
        // `guess` (an experiment): n1 and n2 read, run ahead of n0's `?` and beside each other.
        // The puts write, so they wait for the `?` and for each other.
        let e = has(quote!(guess));
        assert!(!e(0, 1) && !e(1, 2) && e(0, 3) && e(3, 4));
        // Unmarked, `strict` and `calls = write`: n1 and n2 write; they wait for the `?` and
        // each other.
        for attr in [quote!(), quote!(strict), quote!(calls = write)] {
            let e = has(attr);
            assert!(e(0, 1) && e(0, 2) && e(1, 2));
        }
        // `calls = read` wins over `strict`.
        let e = has(quote!(strict, calls = read));
        assert!(!e(0, 1) && !e(1, 2));
        // `calls = write_independent`: writes, so behind the `?`; but they commute, so no
        // edges between them, nor between the two puts.
        let e = has(quote!(calls = write_independent));
        assert!(e(0, 1) && e(0, 2) && !e(1, 2) && e(0, 3) && !e(3, 4));
        // `calls = independent`: n1 and n2 read; nothing is ordered by effects. The puts are
        // still writes, held behind the `?`.
        let e = has(quote!(calls = independent));
        assert!(!e(0, 1) && !e(1, 2) && e(0, 3) && !e(3, 4));
        assert!(Options::parse(quote!(calls = sometimes)).is_err());
    }

    #[test]
    fn files_and_services_order_conflicting_awaits() {
        let r = report(
            Options::parse(quote!(path_text)).unwrap(),
            syn::parse_quote! {
                async fn f(api: &Api) -> Result<(), E> {
                    tokio::fs::write("cfg.toml", b"x").await?;
                    let s = tokio::fs::read_to_string("cfg.toml").await?;
                    let o = tokio::fs::read_to_string("other.toml").await?;
                    api.delete(name).await?;
                    Ok(())
                }
            },
        );
        let e = edges(&r);
        assert!(
            e.iter().any(|w| w.starts_with("write file \"cfg.toml\"")),
            "{e:?}"
        );
        assert!(
            e.iter().any(|w| w.starts_with("may exit before `delete`")),
            "{e:?}"
        );
        // `other.toml` neither conflicts with the write nor is a write: it overlaps.
        assert!(r.regions[0].levels[0].len() >= 2);
    }

    #[test]
    fn literal_paths_are_compared_when_compiling() {
        let region = |f: ItemFn| {
            let r = report(Options::parse(quote!(speculate, path_text)).unwrap(), f);
            r.regions[0].clone()
        };
        // Two literals are compared exactly: a directory and a file inside it stay ordered by an
        // edge, with nothing left to compare at run time, and the labels keep their paths.
        let r = region(syn::parse_quote! {
            async fn f() -> std::io::Result<()> {
                tokio::fs::remove_dir_all("out").await?;
                let a = tokio::fs::read("out/a.txt").await?;
                let b = tokio::fs::read("cfg.toml").await?;
                Ok(())
            }
        });
        assert_eq!(r.runtime_checks, 0);
        assert!(
            r.edges.iter().any(|e| (e.0, e.1) == (0, 1)),
            "{:?}",
            r.edges
        );
        assert!(!format!("{:?}", r.nodes).contains("compared at run time"));
        // A literal against a computed path is still compared at run time.
        let r = region(syn::parse_quote! {
            async fn f(p: &Path) -> std::io::Result<()> {
                tokio::fs::remove_dir_all("out").await?;
                let a = tokio::fs::read(p).await?;
                Ok(())
            }
        });
        assert_eq!(r.runtime_checks, 1);
    }

    #[test]
    fn computed_paths_are_compared_at_run_time() {
        let checks = |f: ItemFn| {
            let r = report(Options::parse(quote!(speculate)).unwrap(), f);
            (r.regions[0].runtime_checks, r.regions[0].changed)
        };
        // Two parameters: concurrent, ordered at run time if they name one file.
        assert_eq!(
            checks(syn::parse_quote! {
                async fn f(a: &Path, b: &Path) -> Result<(), E> {
                    let s = tokio::fs::read_to_string(a).await?;
                    tokio::fs::write(b, b"x").await?;
                    Ok(())
                }
            }),
            (1, true)
        );
        // A path bound in the region to a total value is substituted.
        assert_eq!(
            checks(syn::parse_quote! {
                async fn f(dir: &Path, name: &str) -> Result<(), E> {
                    let p = dir.join(name);
                    let s = tokio::fs::read_to_string(&p).await?;
                    tokio::fs::write(dir.join("out"), b"x").await?;
                    Ok(())
                }
            })
            .0,
            1
        );
        // The same expression is the same file: it stays ordered.
        let same = |f: ItemFn| assert_eq!(checks(f).0, 0);
        same(syn::parse_quote! {
            async fn f(a: &Path) -> Result<(), E> {
                let s = tokio::fs::read_to_string(a).await?;
                tokio::fs::write(a, b"x").await?;
                Ok(())
            }
        });
        // A path from awaited work, or from a `mut` binding, cannot be evaluated at the start.
        same(syn::parse_quote! {
            async fn f(api: &Api, a: &Path) -> Result<(), E> {
                let b = api.locate().await?;
                let s = tokio::fs::read_to_string(a).await?;
                tokio::fs::write(&b, b"x").await?;
                Ok(())
            }
        });
        same(syn::parse_quote! {
            async fn f(a: &Path, mut b: PathBuf) -> Result<(), E> {
                let s = tokio::fs::read_to_string(a).await?;
                tokio::fs::write(&b, b"x").await?;
                Ok(())
            }
        });
    }

    #[test]
    fn urls_and_redis_keys_are_compared_at_run_time() {
        let checks = |f: ItemFn| {
            let r = report(Options::parse(quote!(speculate)).unwrap(), f);
            (r.regions[0].runtime_checks, r.regions[0].changed)
        };
        // A GET of one computed URL and a PUT of another: concurrent, ordered if they overlap.
        assert_eq!(
            checks(syn::parse_quote! {
                async fn f(client: &Client, a: &str, b: &str) -> Result<(), E> {
                    let r = client.request(Method::GET, a).send().await?;
                    client.request(Method::PUT, b).send().await?;
                    Ok(())
                }
            }),
            (1, true)
        );
        // A POST may change anything: no URL makes it safe, so it stays in order.
        assert_eq!(
            checks(syn::parse_quote! {
                async fn f(client: &Client, a: &str, b: &str) -> Result<(), E> {
                    let r = client.request(Method::GET, a).send().await?;
                    client.request(Method::POST, b).send().await?;
                    Ok(())
                }
            }),
            (0, false)
        );
        // Redis: a GET and a SET of computed keys, each on a connection of its own (through one
        // `&mut con`, the borrow already orders them).
        assert_eq!(
            checks(syn::parse_quote! {
                async fn f(pool: &Pool, a: &str, b: &str) -> Result<(), E> {
                    let v: String = redis::cmd("GET").arg(a).query_async(&mut pool.get()).await?;
                    redis::cmd("SET").arg(b).arg(1).query_async::<()>(&mut pool.get()).await?;
                    Ok(())
                }
            }),
            (1, true)
        );
    }

    #[test]
    fn per_item_files_are_checked_at_run_time() {
        let check = |f: ItemFn| {
            let r = report(Options::parse(quote!(speculate)).unwrap(), f);
            assert!(r.loops[0].changed, "{:?}", r.loops);
            r.loops[0].check.clone()
        };
        // The path is computed from the item: evaluated ahead for every item.
        let checked = |c: String| assert_eq!(c, "checked at run time");
        checked(check(syn::parse_quote! {
            async fn f(dir: &Path, names: &[String]) -> Result<(), E> {
                for name in names {
                    let path = dir.join(name);
                    let old = tokio::fs::read_to_string(&path).await?;
                    std::fs::write(&path, old)?;
                }
                Ok(())
            }
        }));
        checked(check(syn::parse_quote! {
            async fn f(names: &[String]) -> Result<(), E> {
                for (i, name) in names.iter().enumerate() {
                    tokio::fs::write(format!("{name}.json"), b"x").await?;
                }
                Ok(())
            }
        }));
        // URLs and Redis keys are checked like files: a PUT per item, to the item's own URL.
        checked(check(syn::parse_quote! {
            async fn f(client: &Client, ids: &[u64]) -> Result<(), E> {
                for id in ids {
                    let url = format!("/items/{id}");
                    let old = client.request(Method::GET, &url).send().await?;
                    client.request(Method::PUT, &url).send().await?;
                }
                Ok(())
            }
        }));
        // Only reads: nothing to check.
        assert_eq!(
            check(syn::parse_quote! {
                async fn f(names: &[String]) -> Result<(), E> {
                    for name in names {
                        let s = tokio::fs::read_to_string(format!("{name}.json")).await?;
                    }
                    Ok(())
                }
            }),
            ""
        );
        // Paths that cannot be evaluated ahead keep the assumption, and say why.
        let assumed = |c: String, why: &str| {
            assert!(c.starts_with("assumed distinct") && c.contains(why), "{c}")
        };
        assumed(
            check(syn::parse_quote! {
                async fn f(api: &Api, names: &[String]) -> Result<(), E> {
                    for name in names {
                        let path = api.get_path(name).await?;
                        tokio::fs::write(&path, b"x").await?;
                    }
                    Ok(())
                }
            }),
            "computed in the body",
        );
        assumed(
            check(syn::parse_quote! {
                async fn f(paths: &[PathBuf]) -> Result<(), E> {
                    for i in 0..paths.len() {
                        tokio::fs::write(&paths[i], b"x").await?;
                    }
                    Ok(())
                }
            }),
            "may panic",
        );
        assumed(
            check(syn::parse_quote! {
                async fn f(pairs: Vec<(String, u8)>) -> Result<(), E> {
                    for (mut name, n) in pairs {
                        tokio::fs::write(&name, [n]).await?;
                    }
                    Ok(())
                }
            }),
            "`mut`",
        );
        // `independent` is the programmer's word for it.
        assert_eq!(
            check(syn::parse_quote! {
                async fn f(names: &[String]) -> Result<(), E> {
                    #[psync::independent]
                    for name in names {
                        tokio::fs::write(format!("{name}.json"), b"x").await?;
                    }
                    Ok(())
                }
            }),
            ""
        );
    }

    /// `#[psync::par]` on a streamed loop: the ready rests run together on threads, when they
    /// share nothing they write.
    #[test]
    fn par_runs_streamed_rests_on_threads_when_they_share_no_write() {
        // Each rest writes its own table's file: compared at run time.
        let own_files: ItemFn = syn::parse_quote! {
            async fn f(db: &Db, to: &Path, tables: Vec<String>) {
                #[psync::stream]
                #[psync::par]
                for t in tables {
                    let rows = db.read_rows(&t).await;
                    let text = render(&rows);
                    std::fs::write(to.join(format!("{t}.yaml")), text).unwrap();
                }
            }
        };
        let l = &report(Options::default(), own_files).loops[0];
        assert!(l.changed, "{l:?}");
        assert_eq!(l.stream, "rests streamed, on threads");
        assert!(l.plan.ends_with(" streamed par"), "{}", l.plan);
        assert_eq!(l.check, "checked at run time");

        // A count every rest adds to: it outlives an item.
        let shared: ItemFn = syn::parse_quote! {
            async fn f(db: &Db, tables: Vec<String>) -> usize {
                let mut n = 0;
                #[psync::stream]
                #[psync::par]
                for t in tables {
                    let rows = db.read_rows(&t).await;
                    n += rows.len();
                }
                n
            }
        };
        let l = &report(Options::default(), shared).loops[0];
        assert!(
            l.stream
                .starts_with("rests streamed, not on threads: its rest writes `n`"),
            "{}",
            l.stream
        );
        assert!(l.plan.ends_with(" streamed"), "{}", l.plan);

        // A rest that may end the loop runs in a closure, which cannot.
        let jumps: ItemFn = syn::parse_quote! {
            async fn f(db: &Db, to: &Path, tables: Vec<String>) -> Result<(), E> {
                #[psync::stream]
                #[psync::par]
                for t in tables {
                    let rows = db.read_rows(&t).await;
                    std::fs::write(to.join(format!("{t}.yaml")), render(&rows))?;
                }
                Ok(())
            }
        };
        let l = &report(Options::default(), jumps).loops[0];
        assert_eq!(
            l.stream,
            "rests streamed, not on threads: its rest may end the loop (`?`, `return`, `break` or `continue`)"
        );

        // Without `#[psync::stream]`, `#[psync::par]` asks nothing of the loop.
        let unstreamed: ItemFn = syn::parse_quote! {
            async fn f(db: &Db, to: &Path, tables: Vec<String>) {
                #[psync::par]
                for t in tables {
                    let rows = db.read_rows(&t).await;
                    std::fs::write(to.join(format!("{t}.yaml")), render(&rows)).unwrap();
                }
            }
        };
        let l = &report(Options::default(), unstreamed).loops[0];
        assert!(l.stream.is_empty() && !l.plan.contains("streamed"), "{l:?}");
    }

    #[test]
    fn stream_streams_a_read_only_prefix_with_a_synchronous_rest() {
        let streamed: ItemFn = syn::parse_quote! {
            async fn f(db: &Db, tables: Vec<String>) -> usize {
                let mut n = 0;
                #[psync::stream]
                for t in tables {
                    let rows = db.read_rows(&t).await;
                    n += rows.len();
                }
                n
            }
        };
        let r = report(Options::default(), streamed);
        let l = &r.loops[0];
        assert!(l.changed, "{l:?}");
        assert_eq!(l.stream, "rests streamed");
        assert!(l.plan.ends_with(" streamed"), "{}", l.plan);

        // A prefix that writes: cancelling it mid-way, when a rest ends the loop, could leave
        // half a write.
        let writes: ItemFn = syn::parse_quote! {
            async fn f(store: &Store, keys: Vec<String>) -> usize {
                let mut n = 0;
                #[psync::stream]
                for k in keys {
                    let r = store.upload(&k).await;
                    n += r;
                }
                n
            }
        };
        let l = &report(Options::default(), writes).loops[0];
        assert!(l.changed, "{l:?}");
        assert!(
            l.stream.starts_with("rests not streamed: its prefix would"),
            "{}",
            l.stream
        );
        assert!(!l.plan.ends_with(" streamed"), "{}", l.plan);

        // A rest that awaits: the remaining prefixes would not be polled meanwhile.
        let awaits: ItemFn = syn::parse_quote! {
            async fn f(db: &Db, tables: Vec<String>) -> usize {
                let mut n = 0;
                #[psync::stream]
                for t in tables {
                    let rows = db.read_rows(&t).await;
                    n += rows.len();
                    let more = db.read_rows(&n.to_string()).await;
                    n += more.len();
                }
                n
            }
        };
        let l = &report(Options::default(), awaits).loops[0];
        assert!(l.changed, "{l:?}");
        assert_eq!(l.stream, "rests not streamed: its rest awaits");

        // Without the hint: no stream report, today's plan.
        let plain: ItemFn = syn::parse_quote! {
            async fn f(db: &Db, tables: Vec<String>) -> usize {
                let mut n = 0;
                for t in tables {
                    let rows = db.read_rows(&t).await;
                    n += rows.len();
                }
                n
            }
        };
        let l = &report(Options::default(), plain).loops[0];
        assert!(
            l.changed && l.stream.is_empty() && !l.plan.ends_with(" streamed"),
            "{l:?}"
        );
    }

    #[test]
    fn loop_writes_past_exits_are_refused_unless_speculative() {
        let f: ItemFn = syn::parse_quote! {
            async fn f(store: &Store, keys: &[String]) -> Result<(), E> {
                for k in keys {
                    store.upload(k).await?;
                }
                Ok(())
            }
        };
        let r = report(Options::default(), f.clone());
        assert!(
            !r.loops[0].changed && r.loops[0].reason.contains("speculate"),
            "{:?}",
            r.loops
        );
        let options = Options::parse(quote!(speculate)).unwrap();
        assert!(report(options, f).loops[0].changed);
    }

    #[test]
    fn same_target_every_iteration_is_refused() {
        let r = report(
            Options::default(),
            syn::parse_quote! {
                async fn f(store: &Store, keys: &[String]) {
                    for k in keys {
                        let _ = store.put("counter", k).await;
                    }
                }
            },
        );
        assert!(
            r.loops[0].reason.contains("every iteration"),
            "{:?}",
            r.loops
        );
    }

    #[test]
    fn effect_options_parse() {
        let o = Options::parse(quote!(
            strict,
            effects(write(bump), read(peek_all), ordered(log_line))
        ))
        .unwrap();
        assert!(
            o.effects.strict && o.effects.writes == ["bump"] && o.effects.ordered == ["log_line"]
        );
        assert!(Options::parse(quote!(effects(maybe(x)))).is_err());
    }
}
