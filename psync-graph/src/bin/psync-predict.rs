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
//!
//! A trace may hold several runs, separated by lines of `---`. The runs are then grouped by the
//! path they took (the source lines that ran), and each path is printed with how often it was
//! taken, its mean measured and predicted time, and the critical path of its slowest run.
use psync_graph::predict::{Prediction, Sample, predict, predict_paths};
use psync_graph::transform_fn;
use psync_graph::{RegionReport, Report};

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
    let text = std::fs::read_to_string(trace).expect("read trace");
    let runs: Vec<Vec<Sample>> = text
        .split("\n---")
        .map(|run| run.trim_start_matches('-'))
        .map(parse_run)
        .filter(|r| !r.is_empty())
        .collect();
    let name = function.sig.ident.to_string();
    let report = transform_fn(&mut function, &options);
    if runs.len() > 1 {
        let paths = predict_paths(&report, &runs);
        let (seq, pred) = paths.iter().fold((0.0, 0.0), |(s, p), q| {
            let n = q.runs.len() as f64;
            (s + q.sequential * n, p + q.predicted * n)
        });
        let n = runs.len() as f64;
        println!(
            "{name}: {} runs, {} path(s); mean {:.1} as measured, {:.1} predicted with psync",
            runs.len(),
            paths.len(),
            seq / n,
            pred / n
        );
        for (k, p) in paths.iter().enumerate() {
            println!(
                "path {k}: {} of {} runs ({:.0}%), lines {:?}: {:.1} -> {:.1}{}",
                p.runs.len(),
                runs.len(),
                100.0 * p.runs.len() as f64 / n,
                p.lines,
                p.sequential,
                p.predicted,
                if p.predicted > 0.0 {
                    format!(" ({:.2}x)", p.sequential / p.predicted)
                } else {
                    String::new()
                }
            );
            let slowest = p
                .runs
                .iter()
                .copied()
                .find(|&r| runs[r].iter().map(|s| s.cost).sum::<u64>() == p.slowest.sequential);
            println!(
                "  its slowest run (run {}): {} -> {}",
                slowest.unwrap_or(p.runs[0]),
                p.slowest.sequential,
                p.slowest.predicted
            );
            print_critical(&report, &p.slowest, "  ");
        }
        return;
    }
    let samples = runs.into_iter().next().unwrap_or_default();
    let p = predict(&report, &samples);
    println!(
        "{name}: {} as measured, {} predicted with psync",
        p.sequential, p.predicted
    );
    if p.predicted > 0 {
        println!("speedup: {:.2}x", p.sequential as f64 / p.predicted as f64);
    }
    print_critical(&report, &p, "");
}

/// One run's samples: `LINE COST` per line, `#` comments and blank lines skipped.
fn parse_run(text: &str) -> Vec<Sample> {
    text.lines()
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
        .collect()
}

/// Each region's and loop's time, and the chain that sets each level: the critical path.
fn print_critical(report: &Report, p: &Prediction, indent: &str) {
    let regions: Vec<&RegionReport> = report.regions.iter().collect();
    for (r, t) in regions.iter().zip(&p.regions) {
        println!("{indent}  region: {} -> {}", t.sequential, t.predicted);
        // A level with no measured time (a branch not taken, a generated statement) says nothing.
        for (k, (cost, chain)) in t.levels.iter().enumerate().filter(|(_, (c, _))| *c > 0) {
            let nodes: Vec<String> = r.chains[*chain]
                .iter()
                .map(|&n| format!("n{n} (line {})", r.nodes[n].line))
                .collect();
            println!(
                "{indent}    level {k}: {cost}, set by {}",
                nodes.join(" -> ")
            );
        }
    }
    for l in &p.loops {
        println!(
            "{indent}  loop `{}`: {} item(s), {} -> {}",
            l.label, l.items, l.sequential, l.predicted
        );
    }
    let unused = p.sequential
        - p.regions.iter().map(|r| r.sequential).sum::<u64>()
        - p.loops.iter().map(|l| l.sequential).sum::<u64>();
    if unused > 0 {
        println!("{indent}  outside any concurrent region or loop: {unused}");
    }
}
