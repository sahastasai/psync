//! The book's playground: `#[psync::graph]` in the browser.
//!
//! Compiled to `wasm32-unknown-unknown`, this crate takes the source of one async function and
//! returns, as JSON, what psync does with it: the dependence graph (`explain`), the code psync
//! generates, and the time of one run before and after, simulated from comments in the code (see
//! [`timing`]). The page talks to it through four C functions, [`play_alloc`], [`play`],
//! [`play_len`] and [`play_free`], so it needs no JavaScript bindings generator.
pub mod timing;

use psync_graph::predict::{Prediction, predict};
use serde::Serialize;
use std::sync::atomic::{AtomicUsize, Ordering};
use syn::spanned::Spanned;

/// The length of the last buffer [`play`] returned.
static LAST_LEN: AtomicUsize = AtomicUsize::new(0);

/// What the playground shows for one function.
#[derive(Debug, Default, Serialize)]
pub struct Output {
    /// Empty when the source was understood; otherwise the reason it was not.
    pub error: String,
    /// The name of the function psync ran on.
    pub function: String,
    /// psync's dependence graph, as `#[psync::graph(explain)]` prints it.
    pub explain: String,
    /// The code psync generates, pretty-printed.
    pub expanded: String,
    /// One run of the function as written, in simulated milliseconds.
    pub sequential_ms: u64,
    /// The same run under psync's schedule.
    pub predicted_ms: u64,
    /// For each concurrent region: its levels, each with its time and the chain that sets it.
    pub levels: Vec<Vec<Level>>,
}

/// One level of a region: how long it takes, and the lines of its slowest chain.
#[derive(Debug, Default, Serialize)]
pub struct Level {
    /// The level's time in simulated milliseconds: its slowest chain's.
    pub ms: u64,
    /// The source lines of that chain's statements, in chain order.
    pub lines: Vec<usize>,
}

/// Run psync on the first function of `source` (the first with `#[psync::graph]`, if any has it).
pub fn run(source: &str) -> Output {
    match try_run(source) {
        Ok(out) => out,
        Err(error) => Output {
            error,
            ..Default::default()
        },
    }
}

fn try_run(source: &str) -> Result<Output, String> {
    let file = syn::parse_file(source).map_err(|e| {
        let at = e.span().start();
        format!("line {}, column {}: {e}", at.line, at.column + 1)
    })?;
    let mut function = pick(&file).ok_or("no function found: write an `async fn`")?;
    let (first, last) = (function.span().start().line, function.span().end().line);
    let mut options =
        psync_graph::cli::options_of(&function).map_err(|e| format!("#[psync::graph]: {e}"))?;
    psync_graph::prepare_specs_in(&function, &mut options, None).map_err(|e| e.to_string())?;
    let name = function.sig.ident.to_string();
    let report = psync_graph::transform_fn(&mut function, &options);
    let trace = timing::trace(source, &report, first, last);
    let prediction = predict(&report, &trace);
    Ok(Output {
        error: String::new(),
        function: name,
        explain: psync_graph::explain(&report),
        expanded: prettyplease::unparse(&syn::File {
            shebang: None,
            attrs: Vec::new(),
            items: vec![syn::Item::Fn(function)],
        }),
        sequential_ms: prediction.sequential,
        predicted_ms: prediction.predicted,
        levels: levels(&report, &prediction),
    })
}

/// The function to show: the first annotated with `graph`, else the first `async fn`, else the
/// first function.
fn pick(file: &syn::File) -> Option<syn::ItemFn> {
    let fns: Vec<&syn::ItemFn> = file
        .items
        .iter()
        .filter_map(|i| match i {
            syn::Item::Fn(f) => Some(f),
            _ => None,
        })
        .collect();
    let annotated = |f: &&&syn::ItemFn| {
        f.attrs
            .iter()
            .any(|a| a.path().segments.last().is_some_and(|s| s.ident == "graph"))
    };
    fns.iter()
        .find(annotated)
        .or_else(|| fns.iter().find(|f| f.sig.asyncness.is_some()))
        .or_else(|| fns.first())
        .map(|f| (*f).clone())
}

fn levels(report: &psync_graph::Report, p: &Prediction) -> Vec<Vec<Level>> {
    report
        .regions
        .iter()
        .zip(&p.regions)
        .map(|(r, t)| {
            t.levels
                .iter()
                .map(|&(ms, chain)| Level {
                    ms,
                    lines: r
                        .chains
                        .get(chain)
                        .map(|c| c.iter().map(|&n| r.nodes[n].line).collect())
                        .unwrap_or_default(),
                })
                .collect()
        })
        .collect()
}

/// Allocate `len` bytes for the page to write the source into.
#[unsafe(no_mangle)]
pub extern "C" fn play_alloc(len: usize) -> *mut u8 {
    let mut buffer = Vec::<u8>::with_capacity(len.max(1));
    let ptr = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    ptr
}

/// Free a buffer from [`play_alloc`] or [`play`].
///
/// # Safety
/// `ptr` and `len` must come from one of those calls, and be freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn play_free(ptr: *mut u8, len: usize) {
    // SAFETY: the caller passes back a buffer this module allocated with this capacity.
    drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
}

/// Run the playground on the UTF-8 source at `ptr..ptr + len` (written into a [`play_alloc`]
/// buffer). Returns the address of the JSON [`Output`]; [`play_len`] gives its length. Free it
/// with [`play_free`].
///
/// # Safety
/// `ptr..ptr + len` must be initialized memory from [`play_alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn play(ptr: *const u8, len: usize) -> *mut u8 {
    // SAFETY: the caller wrote `len` bytes at `ptr`.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let out = match std::str::from_utf8(bytes) {
        Ok(source) => run(source),
        Err(e) => Output {
            error: format!("the source is not UTF-8: {e}"),
            ..Default::default()
        },
    };
    let json = serde_json::to_string(&out).unwrap_or_else(|e| format!("{{\"error\":\"{e}\"}}"));
    let mut bytes = json.into_bytes();
    bytes.shrink_to_fit();
    LAST_LEN.store(bytes.len(), Ordering::Relaxed);
    let ptr = bytes.as_mut_ptr();
    std::mem::forget(bytes);
    ptr
}

/// The length of the buffer the last [`play`] returned.
#[unsafe(no_mangle)]
pub extern "C" fn play_len() -> usize {
    LAST_LEN.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROFILE: &str = r#"
#[psync::graph(effects(read(user, posts, avatar, friends)))]
async fn profile_page(api: &Api, user_id: u64) -> Result<Page, Error> {
    let user = api.user(user_id).await?; // 40 ms
    let posts = api.posts(user_id).await?; // 120 ms
    let avatar = api.avatar(&user.avatar_url).await?; // 60 ms
    let friends = api.friends(user_id).await?; // 80 ms
    Ok(Page { user, posts, avatar, friends })
}
"#;

    #[test]
    fn the_running_example_overlaps_to_its_slowest_chain() {
        let out = run(PROFILE);
        assert_eq!(out.error, "");
        assert_eq!(out.function, "profile_page");
        assert_eq!((out.sequential_ms, out.predicted_ms), (300, 120));
        // `posts`, on line 5, sets the only level.
        assert_eq!(out.levels[0][0].ms, 120);
        assert_eq!(out.levels[0][0].lines, vec![5]);
        assert!(out.explain.contains("level 0"));
        assert!(out.expanded.contains("async fn profile_page"));
    }

    #[test]
    fn a_loop_runs_once_per_item() {
        let source = r#"
#[psync::graph(bound = 2, effects(read(size)))]
async fn sizes(api: &Api, ids: Vec<u64>) -> u64 {
    let mut total = 0;
    for id in ids { // 4 items
        total += api.size(id).await; // 50 ms
    }
    total
}
"#;
        let out = run(source);
        assert_eq!(out.error, "");
        // Four requests of 50 ms, two at a time.
        assert_eq!((out.sequential_ms, out.predicted_ms), (200, 100));
    }

    #[test]
    fn errors_name_the_line() {
        let out = run("async fn f() { let x = ; }");
        assert!(out.error.starts_with("line 1"), "{}", out.error);
    }

    #[test]
    fn the_buffer_interface_round_trips() {
        let source = PROFILE.as_bytes();
        let input = play_alloc(source.len());
        // SAFETY: `input` has room for `source`; each buffer is freed once.
        let json = unsafe {
            std::ptr::copy_nonoverlapping(source.as_ptr(), input, source.len());
            let ptr = play(input, source.len());
            let len = play_len();
            play_free(input, source.len());
            let json = String::from_utf8(std::slice::from_raw_parts(ptr, len).to_vec()).unwrap();
            play_free(ptr, len);
            json
        };
        assert!(json.contains("\"predicted_ms\":120"), "{json}");
    }
}
