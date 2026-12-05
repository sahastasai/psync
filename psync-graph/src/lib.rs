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
//!    environment conflict (`effects/`), before a write that an earlier exit could skip, and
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
//! one file or service keep their order (`effects/`). What can still differ is unclassified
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
mod options;
pub mod predict;
mod profile;
mod report;
mod rewrite;
mod schedule;
mod specs;
pub mod touches;
pub use options::*;
pub use report::*;

use classify::{Scope, is_psync_attr, pat_idents};
pub use effects::Config as EffectConfig;
pub use effects::{Calls, Verb, fs_reads, verb_of};
use proc_macro2::TokenStream;
use quote::{ToTokens, quote};
use syn::{
    Expr, ItemFn, Local, parse::Parser, punctuated::Punctuated, visit::Visit, visit_mut::VisitMut,
};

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
mod tests;
