//! Exercise answers quote fresh CLI output, including variants requested only in prose.
#![cfg(feature = "cli")]

use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

fn chapter(path: &str) -> String {
    fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../book/src")
            .join(path),
    )
    .unwrap()
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn agrees(book: &str, output: &str, quote: &str) -> bool {
    !quote.trim().is_empty()
        && normalize(book).contains(&normalize(quote))
        && normalize(output).contains(&normalize(quote))
}

// Fences in numbered exercises are indented. Keep source lines relative to the
// listing, as the book states; never parse a report as Rust or accept an elision.
fn listing(book: &str, name: &str) -> String {
    let mut code: Vec<&str> = Vec::new();
    let mut in_rust = false;
    for line in book.lines() {
        if let Some((_, fence)) = line.split_once("```") {
            if in_rust {
                let indent = code
                    .iter()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.len() - s.trim_start().len())
                    .min()
                    .unwrap_or(0);
                let source = code
                    .iter()
                    .map(|s| s.get(indent..).unwrap_or(""))
                    .collect::<Vec<_>>()
                    .join("\n")
                    + "\n";
                if source.contains(&format!("fn {name}(")) && !source.contains("/* ... */") {
                    return source;
                }
                code.clear();
                in_rust = false;
            } else {
                in_rust = fence.starts_with("rust");
            }
        } else if in_rust {
            code.push(line);
        }
    }
    panic!("missing complete listing for {name}");
}

struct Input(PathBuf);
impl Drop for Input {
    fn drop(&mut self) {
        fs::remove_file(&self.0).unwrap();
    }
}

fn expand(source: &str, name: &str) -> Value {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "psync-book-answer-{}-{}-{name}.rs",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
    ));
    let mut input = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    let file = Input(path);
    input.write_all(source.as_bytes()).unwrap();
    let line = source
        .lines()
        .position(|l| l.contains(&format!("fn {name}(")))
        .unwrap()
        + 1;
    let run = Command::new(env!("CARGO_BIN_EXE_psync-expand"))
        .arg(&file.0)
        .arg(line.to_string())
        .env_remove("PSYNC_FACTS")
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    serde_json::from_slice(&run.stdout).unwrap()
}

fn check(book: &str, result: &Value, quotes: &[&str]) {
    let output = result["explain"].as_str().unwrap();
    for quote in quotes {
        assert!(
            agrees(book, output, quote),
            "quote missing from book or CLI: {quote}\n{output}"
        );
    }
}

#[test]
fn access_answers() {
    let book = chapter("internals/access.md");
    let source = listing(book.split_once("## Exercises").unwrap().1, "f");
    let result = expand(&source, "f");
    check(
        &book,
        &result,
        &[
            "n3 -> n5 (writes `seen`)",
            "n3 -> n6 (reads `n`)",
            "n2 -> n5 (effect order)",
        ],
    );
    assert_eq!(
        result["report"]["regions"][0]["levels"],
        serde_json::json!([[0], [1, 3], [2], [4], [5]])
    );
    for line in ["n0", "n1->n2 || n4", "n3", "n5", "n6"] {
        assert!(
            book.contains(&format!("`{line}`")),
            "missing level in answer: {line}"
        );
    }
}

#[test]
fn classification_answers() {
    let book = chapter("internals/classification.md");
    let result = expand(
        &listing(book.split_once("## Exercises").unwrap().1, "f"),
        "f",
    );
    check(
        &book,
        &result,
        &[
            "barrier: line 7: `let g = m . lock () . await ;`",
            "n2 -> n4 (effect order)",
            "level 1: n0 || n1->n5 || n3",
        ],
    );
    let regions = result["report"]["regions"].as_array().unwrap();
    assert_eq!(regions.len(), 2);
    let effects: Vec<_> = regions[0]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, n)| n["effect"] == true)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(effects, [2, 4]);
}

#[test]
fn explain_answers() {
    let book = chapter("guide/explain.md");
    let result = expand(&listing(&book, "digest"), "digest");
    check(
        &book,
        &result,
        &["level 1: n1 || n3", "level 2: n2", "level 3: n4"],
    );
    let region = &result["report"]["regions"][0];
    for field in ["chains", "levels"] {
        let quote = format!(
            "\"{field}\": {}",
            serde_json::to_string(&region[field]).unwrap()
        );
        // JSON's insignificant spaces differ from prose formatting.
        assert!(
            book.replace(' ', "").contains(&quote.replace(' ', "")),
            "{quote}"
        );
    }
    let source = listing(&book, "report");
    let different = source.replacen("get_totals(\"sales\")", "get_totals(\"orders\")", 1);
    assert_ne!(source, different);
    let result = expand(&different, "report");
    check(&book, &result, &["n0 || n1 || n2"]);
    assert_eq!(
        result["report"]["regions"][0]["edges"],
        serde_json::json!([])
    );
    let refresh = source.replace("cache.lookup", "cache.refresh");
    check(
        &book,
        &expand(&refresh, "report"),
        &["n2: hits = refresh() [await] {write unknown (refresh)}"],
    );
    let specified = refresh.replace("graph(explain)", "graph(explain, effects(write(refresh)))");
    check(
        &book,
        &expand(&specified, "report"),
        &["n0 -> n2 (may exit before `refresh` runs)"],
    );
    let profile = listing(&chapter("guide/concepts.md"), "profile_page")
        .replace("(effects(read(user, posts, avatar, friends)))", "");
    let result = expand(&profile, "profile_page");
    check(
        &book,
        &result,
        &["unclassified (ordered writes to anything): user, posts, avatar, friends"],
    );
    assert_eq!(result["changed"], false);
    assert_eq!(
        result["report"]["regions"][0]["levels"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
}

#[test]
fn schedule_answers() {
    let book = chapter("internals/schedule.md");
    let source = listing(book.split_once("## Exercises").unwrap().1, "crossing");
    check(
        &book,
        &expand(&source, "crossing"),
        &["level 0: n0 || n1", "level 1: n2 || n3"],
    );
    let edited = source.replace("io(T, a1 + a2)", "io(T, a2 + 1)");
    assert_ne!(source, edited);
    check(
        &book,
        &expand(&edited, "crossing"),
        &["level 0: n0->n2 || n1->n3"],
    );
}

#[test]
fn patterns_answer_one() {
    let book = chapter("guide/patterns.md");
    let answer = book.split_once("<summary>Answers</summary>").unwrap().1;
    let result = expand(&listing(answer, "two_queries"), "two_queries");
    check(
        answer,
        &result,
        &[
            "barrier: line 5: `# [psync :: seq] let b = conn . query (2) . await ;`: marked #[psync::seq]",
        ],
    );
    assert_eq!(result["changed"], false);
    assert_eq!(result["report"]["regions"], serde_json::json!([]));
    assert!(answer.contains("\"changed\": false"));
}

#[test]
fn pattern_controls_detect_layout_and_annotation_changes() {
    let book = chapter("guide/patterns.md");
    let answer = book.split_once("<summary>Answers</summary>").unwrap().1;
    let source = listing(answer, "two_queries");
    let quote = "barrier: line 5: `# [psync :: seq] let b = conn . query (2) . await ;`: marked #[psync::seq]";
    let shifted = expand(&format!("\n{source}"), "two_queries");
    assert!(!agrees(answer, shifted["explain"].as_str().unwrap(), quote));
    let unmarked = source.replace("#[psync::seq]", "");
    let result = expand(&unmarked, "two_queries");
    assert_eq!(result["changed"], true);
    assert!(!agrees(answer, result["explain"].as_str().unwrap(), quote));
}

#[test]
fn historical_level_and_provenance_drifts_are_rejected() {
    let book = chapter("internals/access.md");
    let result = expand(
        &listing(book.split_once("## Exercises").unwrap().1, "f"),
        "f",
    );
    let stale = "level 0: n0->n3 || n1->n2 || n4";
    assert!(!agrees(stale, result["explain"].as_str().unwrap(), stale));

    let book = chapter("internals/classification.md");
    let result = expand(
        &listing(book.split_once("## Exercises").unwrap().1, "f"),
        "f",
    );
    let stale = "level 1: n0 || n1->n5 || n2->n3";
    assert!(!agrees(stale, result["explain"].as_str().unwrap(), stale));

    let source = listing(&chapter("guide/concepts.md"), "profile_page");
    let result = expand(&source, "profile_page");
    let book = chapter("guide/explain.md");
    check(
        &book,
        &result,
        &[
            "n0: user = user()? [await] {read `api` `user_id` (user; spec: `effects(..)` in the attribute)}",
            "n1: posts = posts()? [await] {read `api` `user_id` (posts; spec: `effects(..)` in the attribute)}",
            "n2: avatar = avatar()? [await] {read `api` `user . avatar_url` (avatar; spec: `effects(..)` in the attribute)}",
            "n3: friends = friends()? [await] {read `api` `user_id` (friends; spec: `effects(..)` in the attribute)}",
        ],
    );
    let stale = "n0: user = user()? [await] {read `api` `user_id` (user)}";
    assert!(!agrees(stale, result["explain"].as_str().unwrap(), stale));
}

#[test]
fn proofs_answer_five_allows_ordered_conflicts_in_one_chain() {
    let source = listing(&chapter("guide/explain.md"), "report");
    let result = expand(&source, "report");
    check(
        &chapter("foundations/proofs.md"),
        &result,
        &["level 0: n0->n1 || n2"],
    );
    let region = &result["report"]["regions"][0];
    assert_eq!(region["chains"], serde_json::json!([[0, 1], [2]]));
    assert_eq!(region["levels"], serde_json::json!([[0, 1]]));
    assert_eq!(region["edges"][0][0], 0);
    assert_eq!(region["edges"][0][1], 1);
}

#[test]
fn stale_quotes_and_missing_sources_are_rejected() {
    let book = "level 0: n0 || n1\nlevel 1: n2";
    assert!(agrees(book, book, "level 0: n0 || n1"));
    assert!(!agrees("level 0: n0->n1", book, "level 0: n0->n1"));
    assert!(!agrees(book, "level 0: n0->n1", "level 0: n0 || n1"));
    assert!(!agrees(book, book, ""));
    assert!(!agrees(book, book, " \n "));
    assert!(
        std::panic::catch_unwind(|| listing("```rust\nfn f() { /* ... */ }\n```", "f")).is_err()
    );
    assert!(std::panic::catch_unwind(|| listing("no source", "f")).is_err());
    let indented = "1. ```rust,ignore\n   #[psync::graph]\n   async fn f() {}\n   ```";
    assert_eq!(listing(indented, "f"), "#[psync::graph]\nasync fn f() {}\n");
}
