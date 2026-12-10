//! Declaring and presenting examples.
//!
//! [`example!`] compiles one function twice from the same source: `sequential` with
//! `#[psync::graph(off)]` (exactly as written) and `graph` with `#[psync::graph]`. It also keeps
//! the source text, so the suite can print the original and the code psync generates from it
//! (by calling the same generator the attribute uses).

use std::{future::Future, pin::Pin, time::Duration};

/// A boxed run of one version of an example, with its result rendered for comparison.
pub type Run = Box<dyn Fn() -> Pin<Box<dyn Future<Output = String>>>>;

pub struct Example {
    /// Where the shape comes from (repository, function, audit id).
    pub origin: &'static str,
    /// The concurrency pattern.
    pub pattern: &'static str,
    /// What psync overlaps.
    pub summary: &'static str,
    /// The function's source (the attribute's options, then the item).
    pub options: &'static str,
    pub source: &'static str,
    pub sequential: Run,
    pub graph: Run,
    /// The sequential version, timing each statement that awaits (`#[psync::graph(profile)]`).
    pub profiled: Run,
    /// The same function under ReSynchronizer's rules (`#[psync::graph(baseline = resync)]`),
    /// without the example's hints, which that tool does not have.
    pub resync: Run,
    /// The file the example is declared in, for its line numbers.
    pub file: &'static str,
}

/// Declare an example. `call` builds the future from `f`, which names either version.
macro_rules! example {
    (
        origin: $origin:literal,
        pattern: $pattern:literal,
        summary: $summary:literal,
        options: ($($options:tt)*),
        call: |$f:ident| $call:expr,
        async fn $name:ident $($rest:tt)*
    ) => {
        pub mod $name {
            #[allow(unused_imports)]
            use super::*;
            pub mod sequential {
                #[allow(unused_imports)]
                use super::*;
                #[psync::graph(off)]
                pub async fn $name $($rest)*
            }
            pub mod graph {
                #[allow(unused_imports)]
                use super::*;
                #[psync::graph($($options)*)]
                pub async fn $name $($rest)*
            }
            pub mod profiled {
                #[allow(unused_imports)]
                use super::*;
                #[psync::graph(profile, $($options)*)]
                pub async fn $name $($rest)*
            }
            pub mod resync {
                #[allow(unused_imports)]
                use super::*;
                #[psync::graph(baseline = resync)]
                pub async fn $name $($rest)*
            }
            pub fn example() -> $crate::show::Example {
                $crate::show::Example {
                    origin: $origin,
                    pattern: $pattern,
                    summary: $summary,
                    options: stringify!($($options)*),
                    source: stringify!(async fn $name $($rest)*),
                    sequential: Box::new(|| {
                        let $f = sequential::$name;
                        Box::pin(async move { format!("{:?}", $call.await) })
                    }),
                    graph: Box::new(|| {
                        let $f = graph::$name;
                        Box::pin(async move { format!("{:?}", $call.await) })
                    }),
                    profiled: Box::new(|| {
                        let $f = profiled::$name;
                        Box::pin(async move { format!("{:?}", $call.await) })
                    }),
                    resync: Box::new(|| {
                        let $f = resync::$name;
                        Box::pin(async move { format!("{:?}", $call.await) })
                    }),
                    file: file!(),
                }
            }
        }
    };
}
pub(crate) use example;

/// Pretty-print a function's source.
pub fn pretty(item: &syn::ItemFn) -> String {
    prettyplease::unparse(&syn::File {
        shebang: None,
        attrs: Vec::new(),
        items: vec![syn::Item::Fn(item.clone())],
    })
}

/// The original function and psync's rewrite of it, pretty-printed, plus the graph summary.
pub fn rewrite(example: &Example) -> (String, String, String) {
    let original: syn::ItemFn = syn::parse_str(example.source).expect("example source parses");
    let mut options =
        psync_graph::Options::parse(example.options.parse().expect("options")).expect("options");
    options.explain = false;
    let mut rewritten = original.clone();
    let report = psync_graph::transform_fn(&mut rewritten, &options);
    (
        pretty(&original),
        pretty(&rewritten),
        psync_graph::explain(&report),
    )
}

/// psync's report for the example, with the line numbers of the file it is declared in.
pub fn report(example: &Example) -> psync_graph::Report {
    let (mut function, offset, options) = parsed(example);
    let mut report = psync_graph::transform_fn(&mut function, &options);
    let shift = |l: &mut usize| {
        if *l != 0 {
            *l += offset;
        }
    };
    for r in &mut report.regions {
        for n in &mut r.nodes {
            shift(&mut n.line);
            shift(&mut n.end_line);
        }
    }
    for l in &mut report.loops {
        shift(&mut l.line);
        shift(&mut l.end_line);
        for (first, last) in &mut l.prefetched_lines {
            shift(first);
            shift(last);
        }
    }
    report
}

/// Every statement of the example with the effects psync gives it, with the line numbers of the
/// file it is declared in: what each run's touches must stay within.
pub fn statements(example: &Example) -> Vec<psync_graph::touches::Statement> {
    let (function, offset, options) = parsed(example);
    let mut statements = psync_graph::touches::statements(&function, &options);
    for s in &mut statements {
        s.line += offset;
        s.end_line += offset;
    }
    statements
}

/// The example's function, parsed from its file, with the number of lines before it there and
/// its options.
fn parsed(example: &Example) -> (syn::ItemFn, usize, psync_graph::Options) {
    let name = syn::parse_str::<syn::ItemFn>(example.source)
        .expect("example source parses")
        .sig
        .ident
        .to_string();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(example.file);
    let text = std::fs::read_to_string(&path).expect("example file");
    // The function sits inside `example! { .. }`, which `syn` does not look into: parse it from
    // its own line on, so line 1 there is this line.
    let at = text
        .find(&format!("async fn {name}("))
        .unwrap_or_else(|| panic!("`async fn {name}` in {}", path.display()));
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let offset = text[..start].lines().count();
    let function: syn::ItemFn =
        syn::parse_str(&text[start..at + body_end(&text[at..])]).expect("example function parses");
    let options =
        psync_graph::Options::parse(example.options.parse().expect("options")).expect("options");
    (function, offset, options)
}

/// The length of `text` up to the end of the first brace-delimited body (braces inside string
/// literals do not count).
fn body_end(text: &str) -> usize {
    let (mut depth, mut in_str, mut escaped) = (0usize, false, false);
    for (i, c) in text.char_indices() {
        match (in_str, c) {
            (true, _) if escaped => escaped = false,
            (true, '\\') => escaped = true,
            (true, '"') | (false, '"') => in_str = !in_str,
            (false, '{') => depth += 1,
            (false, '}') => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
    }
    text.len()
}

pub fn ms(d: Duration) -> String {
    format!("{:.1} ms", d.as_secs_f64() * 1e3)
}

/// Indent every line of `text`.
pub fn indent(text: &str) -> String {
    text.lines().map(|l| format!("    {l}\n")).collect()
}
