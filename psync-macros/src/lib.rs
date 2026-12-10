//! `#[psync::graph]`: run the independent awaits of an async function concurrently.
//! The analysis and code generation live in `psync-graph`; see its documentation.
use proc_macro::TokenStream;

/// Build the function's await dependency graph and run independent work concurrently.
///
/// Options:
/// - `bound = N` caps concurrent loop iterations (default 16);
/// - `explain` prints the graph at compile time;
/// - `off` compiles the function as written (for comparisons; `PSYNC_GRAPH=off` does it for all);
/// - `strict` treats awaited calls psync cannot classify as writes to an unknown resource;
/// - `calls = read | write | write_independent | independent` marks the whole function: how
///   unclassified awaited calls are taken (overriding `strict`), and, for the `independent` forms,
///   that every statement's effects commute with the others';
/// - `speculate` lets writes run before earlier exits everywhere in the function;
/// - `effects(read(a, ..), write(b, ..), ordered(c, ..))` names more verbs for the effect analysis;
/// - `observe(x, ..)`: the hidden state behind the binding `x` (a `Mutex` log, a counter) is
///   measured on purpose; certificates list it and hide it, and `cargo psync check` does not
///   report it (`#[psync::observed]` does the same for a `static`);
/// - `yield_every = N` makes every loop of async code yield to the executor every `N` iterations
///   (preemption points for cooperative executors);
/// - `crate = path` names the psync crate in generated code.
///
/// Hints inside the function: `#[psync::seq]`, `#[psync::fresh]`, `#[psync::independent]`,
/// `#[psync::speculate]`.
///
/// ```ignore
/// #[psync::graph(bound = 8)]
/// async fn sizes(store: &Store, keys: &[String]) -> Result<u64, Error> {
///     let mut total = 0;
///     for key in keys {
///         total += store.head(key).await?.size; // up to 8 HEADs in flight
///     }
///     Ok(total)
/// }
/// ```
#[proc_macro_attribute]
pub fn graph(attr: TokenStream, item: TokenStream) -> TokenStream {
    psync_graph::expand(attr.into(), item.into())
        .unwrap_or_else(|e| e.to_compile_error())
        .into()
}

/// Hint: keep this statement in its original position inside a `#[psync::graph]` function.
/// Outside one, stable Rust rejects a custom
/// attribute on a statement or expression (E0658): the graph macro removes it before the compiler
/// sees it.
#[proc_macro_attribute]
pub fn seq(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Hint on a `let`: each concurrent branch that uses this binding evaluates its initializer
/// again instead of sharing the value, e.g. `#[psync::fresh] let pool = &mut context.pool();`
/// gives every branch its own pooled connection.
/// Outside `#[psync::graph]`, stable Rust rejects a custom
/// attribute on a statement or expression (E0658): the graph macro removes it before the compiler
/// sees it.
#[proc_macro_attribute]
pub fn fresh(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Hint on a `for` loop: the programmer asserts that an iteration's awaited work does not depend
/// on what earlier iterations wrote, so psync may run it ahead even where it cannot prove that.
/// On a statement: its effects on outside resources commute with those of the statements around
/// it (two writes to different objects through one client), so they need not keep their order.
///
/// Outside `#[psync::graph]`, stable Rust rejects a custom
/// attribute on a statement or expression (E0658): the graph macro removes it before the compiler
/// sees it.
#[proc_macro_attribute]
pub fn independent(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Hint on a statement of a synchronous `#[psync::graph]` function: it is worth a thread (a
/// slow call psync cannot recognize by its path, such as a helper that downloads a file). psync
/// may then run it on another thread beside independent statements. Outside a synchronous
/// `#[psync::graph]` function it has no effect, and on a statement it does not compile (E0658).
#[proc_macro_attribute]
pub fn par(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// A resource spec at its first use: what a method of a resource does, declared instead of
/// guessed, e.g. `#[psync::spec(read)] let hits = es.post_search(q).await?;` (a search sent as
/// `POST` only reads). `#[psync::spec(post_search = read)]` names the method when the statement
/// calls several. The spec is remembered for later calls of the same method on receivers of the
/// same written type (or the same receiver, if its type is not written) in this function. The
/// same form goes in the crate's `psync.toml` under `[spec]`. Outside `#[psync::graph]`, stable
/// Rust rejects a custom attribute on a statement (E0658).
#[proc_macro_attribute]
pub fn spec(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Hint on a statement or `for` loop: its writes (to files, services, the network) may run ahead
/// of an earlier `?`, `return` or `break`, or for later loop items before an earlier item ends the
/// loop. The programmer asserts that performing them when sequential code would not have is
/// harmless (idempotent uploads, cache fills).
/// Outside `#[psync::graph]`, stable Rust rejects a custom
/// attribute on a statement or expression (E0658): the graph macro removes it before the compiler
/// sees it.
#[proc_macro_attribute]
pub fn speculate(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Hint on a prefetched `for` loop in async code: run each item's rest as soon as that item's
/// prefix (and every earlier one) has finished, while later prefixes are still running, so the
/// rests' CPU work overlaps the prefixes' I/O. psync streams only a loop whose prefix writes
/// nothing and whose rest does not await; it reports why otherwise. It is opt-in because the
/// prefixes' futures stay alive while the rests run, which the borrow checker may reject where the
/// prefixes-first loop compiled.
/// Outside `#[psync::graph]`, stable Rust rejects a custom attribute on an expression (E0658):
/// the graph macro removes it before the compiler sees it.
#[proc_macro_attribute]
pub fn stream(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// On a `static`, or on a `static` inside `thread_local!`: this state is measured on purpose
/// (a counter, a log of the schedule, a test clock), so psync's certificates list it but do not
/// require concurrent statements to leave it as sequential code would, and `cargo psync check`
/// does not report it as shared state. It leaves a marker the driver reads,
/// `const __PSYNC_OBSERVED_<NAME>: () = ();`, next to the item.
///
/// ```ignore
/// thread_local! {
///     #[psync::observed]
///     static PEAK: Cell<usize> = const { Cell::new(0) };
/// }
/// ```
#[proc_macro_attribute]
pub fn observed(_attr: TokenStream, item: TokenStream) -> TokenStream {
    psync_graph::observed(item.into())
        .unwrap_or_else(|e| e.to_compile_error())
        .into()
}
