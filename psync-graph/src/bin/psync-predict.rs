//! `psync-predict FILE LINE TRACE [BOUND]`: what `#[psync::graph]` would make of a measured run.
//!
//! FILE and LINE pick a function, as for `psync-expand`. TRACE holds one measured call per line:
//! the source line the call was made from and its cost, in any one unit (`# comments` and blank
//! lines are skipped):
//!
//! ```text
//! 12 40
//! 13 35
//! ```
//!
//! The trace is of the function as written, so it records the path that run took. The output is
//! that path's time under psync's schedule, with the chain that sets each level: its critical path.
use psync_graph::predict::{Sample, predict};
use psync_graph::transform_fn;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, file, line, trace, rest @ ..] = args.as_slice() else {
        eprintln!("usage: psync-predict FILE LINE TRACE [BOUND]");
        std::process::exit(2);
    };
    let source = std::fs::read_to_string(file).expect("read file");
    let parsed = syn::parse_file(&source).expect("parse file");
    let Some(mut function) = psync_graph::cli::function_at(&parsed, line.parse().expect("LINE"))
    else {
        eprintln!("no function contains line {line}");
        std::process::exit(1);
    };
    let mut options = psync_graph::cli::options_of(&function).unwrap_or_else(|e| {
        eprintln!("bad #[psync::graph] options: {e}");
        std::process::exit(1);
    });
    if let Some(b) = rest.first() {
        options.bound = b.parse().expect("BOUND");
    }
    let samples: Vec<Sample> = std::fs::read_to_string(trace)
        .expect("read trace")
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .map(|l| {
            let mut words = l.split_whitespace();
            let mut next = |what: &str| -> u64 {
                words
                    .next()
                    .and_then(|w| w.parse().ok())
                    .unwrap_or_else(|| panic!("trace line `{l}`: expected LINE COST, no {what}"))
            };
            Sample {
                line: next("line") as usize,
                cost: next("cost"),
            }
        })
        .collect();
    let name = function.sig.ident.to_string();
    let report = transform_fn(&mut function, &options);
    let p = predict(&report, &samples);
    println!(
        "{name}: {} as measured, {} predicted with psync",
        p.sequential, p.predicted
    );
    if p.predicted > 0 {
        println!("speedup: {:.2}x", p.sequential as f64 / p.predicted as f64);
    }
    for (r, t) in report.regions.iter().zip(&p.regions) {
        println!("  region: {} -> {}", t.sequential, t.predicted);
        for (k, (cost, chain)) in t.levels.iter().enumerate() {
            let nodes: Vec<String> = r.chains[*chain]
                .iter()
                .map(|&n| format!("n{n} (line {})", r.nodes[n].line))
                .collect();
            println!("    level {k}: {cost}, set by {}", nodes.join(" -> "));
        }
    }
    for l in &p.loops {
        println!(
            "  loop `{}`: {} item(s), {} -> {}",
            l.label, l.items, l.sequential, l.predicted
        );
    }
    let unused = p.sequential
        - p.regions.iter().map(|r| r.sequential).sum::<u64>()
        - p.loops.iter().map(|l| l.sequential).sum::<u64>();
    if unused > 0 {
        println!("  outside any concurrent region or loop: {unused}");
    }
}
