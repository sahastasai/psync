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
    // The crate's `psync.toml`: in the nearest directory above FILE with a `Cargo.toml`.
    let crate_dir = std::path::Path::new(file)
        .canonicalize()
        .ok()
        .and_then(|p| {
            p.ancestors()
                .skip(1)
                .find(|d| d.join("Cargo.toml").exists())
                .map(|d| d.to_path_buf())
        });
    if let Err(e) = psync_graph::prepare_specs_in(&function, &mut options, crate_dir.as_deref()) {
        let at = e.span().start();
        eprintln!("{file}:{}:{}: {e}", at.line, at.column + 1);
        std::process::exit(1);
    }
    // With `PSYNC_FACTS` (the `facts.tsv` that `cargo psync` writes), plan as the build does:
    // with the compiler's answer for each call, not its name's guess.
    if let Some(text) =
        std::env::var_os("PSYNC_FACTS").and_then(|p| std::fs::read_to_string(p).ok())
    {
        let path = std::path::Path::new(file);
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        psync_graph::facts::use_facts(Some((
            psync_graph::facts::FactTable::parse(&text),
            path.display().to_string(),
        )));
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
