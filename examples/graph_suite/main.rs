//! `#[psync::graph]` on real-world code shapes from the concurrency audit.
//!
//! Every example reconstructs a function from a popular Rust repository (named in its header),
//! with each I/O call replaced by a timer of realistic latency. For each one the suite prints the
//! original code and its runtime, the code psync generates and its runtime, and the speedup, and
//! checks that both versions return the same result. Both versions run on psync's executor.
//! A third, profiled run of the original gives each statement's time, from which
//! `psync_graph::predict` predicts the rewrite's runtime before it runs (`predicted`).
//!
//! ```sh
//! cargo run --example graph_suite --no-default-features            # everything
//! cargo run --example graph_suite --no-default-features -- --brief # timings only
//! cargo run --example graph_suite --no-default-features -- kube    # matching examples
//! cargo run --example graph_suite --no-default-features -- --brief --resync  # vs ReSynchronizer's rules
//! ```
//!
//! `--resync` also times each function under ReSynchronizer's rules (`baseline = resync`: within
//! one block only, one effect per environment, no hints) and prints the three side by side.

mod runtime;
mod show;

mod chains;
mod late_start;
mod loops;
mod sequential_awaits;

use psync_graph::predict::{Sample, predict};
use show::{indent, ms};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

static TRACE: Mutex<Vec<Sample>> = Mutex::new(Vec::new());
static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// Microseconds since the suite started, for `#[psync::graph(profile)]`.
fn clock() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_micros() as u64
}

fn sink(line: usize, cost: u64) {
    TRACE.lock().expect("trace").push(Sample { line, cost });
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let brief = args.iter().any(|a| a == "--brief");
    let resync = args.iter().any(|a| a == "--resync");
    let mut baseline_rows = Vec::new();
    let filter: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();

    let examples: Vec<_> = [
        sequential_awaits::examples(),
        loops::examples(),
        chains::examples(),
        late_start::examples(),
    ]
    .into_iter()
    .flatten()
    .collect();
    psync::profile::install(clock, sink);
    let mut rows = Vec::new();
    let (mut checked_touches, mut uncovered) = (0, Vec::new());
    for example in examples
        .iter()
        .filter(|e| filter.is_empty() || filter.iter().any(|f| e.origin.contains(f.as_str())))
    {
        let (original, rewritten, graph) = show::rewrite(example);
        runtime::take_touches();
        let (before, t_before) = runtime::time((example.sequential)());
        let (after, t_after) = runtime::time((example.graph)());
        // Every call the two runs made must be one psync's effect list allows.
        let touches = runtime::take_touches();
        checked_touches += touches.len();
        for why in psync_graph::touches::uncovered(&show::statements(example), &touches) {
            uncovered.push(format!("{}: {why}", example.origin));
        }
        assert_eq!(
            before, after,
            "{}: the rewrite changed the result",
            example.origin
        );
        let speedup = t_before.as_secs_f64() / t_after.as_secs_f64();
        TRACE.lock().expect("trace").clear();
        runtime::time((example.profiled)());
        let trace = std::mem::take(&mut *TRACE.lock().expect("trace"));
        let prediction = predict(&show::report(example), &trace);
        let predicted = Duration::from_micros(prediction.predicted);

        println!("{}", "=".repeat(100));
        println!(
            "{}\n{}: {}",
            example.origin, example.pattern, example.summary
        );
        if !brief {
            println!("\n--- initial code ---\n{}", indent(&original));
        }
        println!("initial runtime: {}   (result: {before})", ms(t_before));
        if !brief {
            let attribute = if example.options.is_empty() {
                "#[psync::graph]".to_string()
            } else {
                format!("#[psync::graph({})]", example.options)
            };
            println!("\n--- rewrite ({attribute}) ---\n{}", indent(&rewritten));
            println!("--- dependency graph ---\n{graph}");
        }
        println!(
            "rewrite runtime: {}   (result: {after}; predicted from the profiled run: {})",
            ms(t_after),
            ms(predicted)
        );
        println!("speedup: {speedup:.2}x");
        if resync {
            let (value, t_resync) = runtime::time((example.resync)());
            assert_eq!(
                before, value,
                "{}: the baseline changed the result",
                example.origin
            );
            let baseline = t_before.as_secs_f64() / t_resync.as_secs_f64();
            println!(
                "ReSynchronizer's rules: {}   speedup {baseline:.2}x",
                ms(t_resync)
            );
            baseline_rows.push((example.pattern, example.origin, t_resync, baseline, speedup));
        }
        rows.push((
            example.pattern,
            example.origin,
            t_before,
            t_after,
            predicted,
            speedup,
        ));
    }

    println!(
        "{}\n{:<46} {:>10} {:>10} {:>10} {:>8}  origin",
        "=".repeat(100),
        "pattern",
        "initial",
        "rewrite",
        "predicted",
        "speedup"
    );
    for (pattern, origin, before, after, predicted, speedup) in &rows {
        let origin = origin.split("  ").next().unwrap_or(origin);
        println!(
            "{pattern:<46} {:>10} {:>10} {:>10} {speedup:>7.2}x  {origin}",
            ms(*before),
            ms(*after),
            ms(*predicted)
        );
    }
    let geo = (rows.iter().map(|r| r.5.ln()).sum::<f64>() / rows.len().max(1) as f64).exp();
    println!(
        "geometric mean speedup over {} examples: {geo:.2}x",
        rows.len()
    );
    if resync {
        print_baseline(&baseline_rows);
    }
    // Effects verified: what the stand-ins did, against psync's effect list for each statement.
    println!(
        "footprints: {checked_touches} calls, {} outside psync's effect list",
        uncovered.len()
    );
    assert!(
        uncovered.is_empty(),
        "calls psync's effect list does not allow:\n{}",
        uncovered.join("\n")
    );
}

/// The comparison with ReSynchronizer's rules: per example, its time and speedup next to psync's.
fn print_baseline(rows: &[(&str, &str, Duration, f64, f64)]) {
    println!(
        "{}\n{:<46} {:>10} {:>9} {:>9}  origin",
        "=".repeat(100),
        "pattern",
        "resync",
        "resync",
        "psync"
    );
    for (pattern, origin, t, baseline, psync) in rows {
        let origin = origin.split("  ").next().unwrap_or(origin);
        println!(
            "{pattern:<46} {:>10} {baseline:>8.2}x {psync:>8.2}x  {origin}",
            ms(*t)
        );
    }
    let geo = |f: fn(&(&str, &str, Duration, f64, f64)) -> f64| {
        (rows.iter().map(|r| f(r).ln()).sum::<f64>() / rows.len().max(1) as f64).exp()
    };
    println!(
        "geometric mean over {} examples: ReSynchronizer's rules {:.2}x, psync {:.2}x",
        rows.len(),
        geo(|r| r.3),
        geo(|r| r.4)
    );
}
