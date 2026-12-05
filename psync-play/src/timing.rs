//! Simulated timings for the playground: a trace of one sequential run, built from comments.
//!
//! The playground cannot run the reader's code, so the code says what each wait costs:
//!
//! - an awaited line costs the milliseconds in a `// 120 ms` comment on it, or
//!   [`DEFAULT_MS`] without one;
//! - a `for` loop runs once per item, as many items as its `// 5 items` comment says, or
//!   [`DEFAULT_ITEMS`];
//! - a line marked `// not taken` does not run (a branch the run skips).
//!
//! The trace lists the awaited lines in the order a sequential run reaches them, which is what
//! `psync_graph::predict` needs.
use psync_graph::Report;
use psync_graph::predict::Sample;

/// What an awaited line costs without a `// N ms` comment.
pub const DEFAULT_MS: u64 = 100;
/// How many items a loop has without a `// N items` comment.
pub const DEFAULT_ITEMS: usize = 3;

/// The number before `unit` in the line's `//` comment, if any: `// 40 ms` gives 40 for "ms".
fn comment_number(line: &str, unit: &str) -> Option<u64> {
    // The last `//`: an earlier one may be inside a string.
    let comment = &line[line.rfind("//")? + 2..];
    let words: Vec<&str> = comment.split_whitespace().collect();
    words.windows(2).find_map(|w| {
        let (n, u) = (w[0], w[1].trim_end_matches(|c: char| !c.is_alphanumeric()));
        (u == unit).then(|| n.parse().ok()).flatten()
    })
}

fn not_taken(line: &str) -> bool {
    line.rfind("//")
        .is_some_and(|i| line[i..].contains("not taken"))
}

/// The trace of one sequential run of the lines `first..=last` (1-based) of `source`, with the
/// loops of `report` repeated once per item.
pub fn trace(source: &str, report: &Report, first: usize, last: usize) -> Vec<Sample> {
    let lines: Vec<&str> = source.lines().collect();
    let mut out = Vec::new();
    run(&lines, report, first, last.min(lines.len()), &mut out);
    out
}

fn run(lines: &[&str], report: &Report, first: usize, last: usize, out: &mut Vec<Sample>) {
    let mut n = first;
    while n <= last {
        let text = lines[n - 1];
        if not_taken(text) {
            n += 1;
            continue;
        }
        // A loop starting here (the outermost, if several share the line).
        if let Some(l) = report
            .loops
            .iter()
            .filter(|l| l.line == n && l.end_line > n)
            .max_by_key(|l| l.end_line)
        {
            let items = comment_number(text, "items").map_or(DEFAULT_ITEMS, |k| k as usize);
            for _ in 0..items {
                run(lines, report, n + 1, l.end_line.min(last), out);
            }
            n = l.end_line + 1;
            continue;
        }
        if text.contains(".await") {
            let cost = comment_number(text, "ms").unwrap_or(DEFAULT_MS);
            out.push(Sample { line: n, cost });
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_set_costs_and_counts() {
        assert_eq!(
            comment_number("let a = f().await?; // 40 ms", "ms"),
            Some(40)
        );
        assert_eq!(comment_number("for x in xs { // 5 items", "items"), Some(5));
        assert_eq!(comment_number("let a = f().await;", "ms"), None);
        assert_eq!(comment_number("let s = \"// 9 ms\"; // none", "ms"), None);
        assert!(not_taken("    b = f().await; // not taken"));
    }

    #[test]
    fn loops_repeat_their_body_per_item() {
        let source = "fn f() {\n  a().await; // 10 ms\n  for x in xs { // 2 items\n    b().await; // 5 ms\n  }\n  c().await;\n  d().await; // not taken\n}\n";
        let report = Report {
            loops: vec![psync_graph::LoopReport {
                line: 3,
                end_line: 5,
                ..Default::default()
            }],
            ..Default::default()
        };
        let t: Vec<(usize, u64)> = trace(source, &report, 1, 8)
            .iter()
            .map(|s| (s.line, s.cost))
            .collect();
        assert_eq!(t, vec![(2, 10), (4, 5), (4, 5), (6, DEFAULT_MS)]);
    }
}
