//! `psync-expand FILE LINE [BOUND]`: apply `#[psync::graph]` to the innermost function containing
//! LINE of an existing Rust file and print the generated code and dependency graph as JSON.
//! Lets you see what psync would generate for code you have not annotated yet. A function that
//! already has `#[psync::graph(..)]` is analyzed with those options; BOUND overrides `bound`.
use psync_graph::transform_fn;
use syn::spanned::Spanned;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, file, line, rest @ ..] = args.as_slice() else {
        eprintln!("usage: psync-expand FILE LINE [BOUND]");
        std::process::exit(2);
    };
    let source = std::fs::read_to_string(file).expect("read file");
    let parsed = syn::parse_file(&source).expect("parse file");
    let Some(mut function) = psync_graph::cli::function_at(&parsed, line.parse().expect("LINE"))
    else {
        eprintln!("no function contains line {line}");
        std::process::exit(1);
    };
    let (start, end) = (function.span().start().line, function.span().end().line);
    let mut options = match psync_graph::cli::options_of(&function) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("bad #[psync::graph] options: {e}");
            std::process::exit(1);
        }
    };
    if let Some(b) = rest.first() {
        options.bound = b.parse().expect("BOUND");
    }
    let report = transform_fn(&mut function, &options);
    let changed =
        report.regions.iter().any(|r| r.changed) || report.loops.iter().any(|l| l.changed);
    let name = function.sig.ident.to_string();
    let expanded = prettyplease::unparse(&syn::File {
        shebang: None,
        attrs: Vec::new(),
        items: vec![syn::Item::Fn(function)],
    });
    let out = serde_json::json!({
        "function": name,
        "start_line": start,
        "end_line": end,
        "bound": options.bound,
        "changed": changed,
        "explain": psync_graph::explain(&report),
        "report": report,
        "expanded": expanded,
    });
    println!("{}", serde_json::to_string_pretty(&out).expect("json"));
}
