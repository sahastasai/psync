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
// listing, as the book states; never parse a report as Rust.
fn fences(book: &str) -> Vec<String> {
    let mut found = Vec::new();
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
                found.push(
                    code.iter()
                        .map(|s| s.get(indent..).unwrap_or(""))
                        .collect::<Vec<_>>()
                        .join("\n")
                        + "\n",
                );
                code.clear();
                in_rust = false;
            } else {
                in_rust = fence.starts_with("rust");
            }
        } else if in_rust {
            code.push(line);
        }
    }
    found
}

// The first complete listing of `name`; an elided one is never accepted.
fn listing(book: &str, name: &str) -> String {
    fences(book)
        .into_iter()
        .find(|s| s.contains(&format!("fn {name}(")) && !s.contains("/* ... */"))
        .unwrap_or_else(|| panic!("missing complete listing for {name}"))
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

fn edit(source: &str, from: &str, to: &str) -> String {
    assert!(source.contains(from), "edit target missing: {from}");
    source.replacen(from, to, 1)
}

fn speculate(source: &str, head: &str) -> String {
    edit(source, head, &format!("#[psync::speculate]\n    {head}"))
}

fn expanded_agrees(book: &str, result: &Value, quote: &str) {
    let code = result["expanded"].as_str().unwrap();
    assert!(agrees(book, code, quote), "{quote}\n{code}");
}

#[test]
fn guide_loops_answers() {
    let book = chapter("guide/loops.md");
    let (_, exercises) = book.split_once("\n## Exercises").unwrap();
    let base = listing(&book, "sizes");
    let tags = edit(
        &edit(
            &base,
            "let meta = store.head(key).await?;\n",
            "let meta = store.head(key).await?;\n        let tags = store.tags(key).await?;\n",
        ),
        "total += meta.size;",
        "total += meta.size + tags.len() as u64;",
    );
    check(
        &book,
        &expand(&tags, "sizes"),
        &["write unknown (tags) vs read `store` `key` (head), which every iteration performs"],
    );
    let declared = edit(
        &tags,
        "graph(bound = 8)",
        "graph(bound = 8, effects(read(tags)))",
    );
    check(
        &book,
        &expand(&declared, "sizes"),
        &["prefetch [meta = head()?, tags = tags()?], 8 at a time"],
    );
    let touch = edit(
        &base,
        "let meta = store.head(key).await?;\n",
        "let meta = store.head(key).await?;\n        store.touch(key).await?;\n",
    );
    check(
        &book,
        &expand(&touch, "sizes"),
        &["prefetch [meta = head()?], 8 at a time"],
    );
    check(
        &book,
        &expand(&speculate(&touch, "for key in keys"), "sizes"),
        &["prefetch [meta = head()?, touch()?]"],
    );
    // Exercises 3-5 show bare functions; the reader adds the attribute.
    let graph = |name| format!("#[psync::graph]\n{}", listing(exercises, name));
    let same = graph("save_all");
    let same_file = "would write file \"out.json\" (fs::write) in every iteration at once";
    check(&book, &expand(&same, "save_all"), &[same_file]);
    check(
        &book,
        &expand(&speculate(&same, "for item in items"), "save_all"),
        &[same_file],
    );
    check(
        &book,
        &expand(&edit(&same, "\"out.json\"", "format!(\"{}.json\", item.id)"), "save_all"),
        &["prefetch [bytes = item . json (), fs::write()], 16 at a time; per-item targets checked at run time"],
    );
    let carried = graph("sizes");
    assert!(carried.contains("head(key, last)"));
    check(
        &book,
        &expand(&carried, "sizes"),
        &["reads `last`, which the loop body writes"],
    );
    check(
        &book,
        &expand(&graph("first_big"), "first_big"),
        &["prefetch [meta = head()], 16 at a time"],
    );
}

#[test]
fn internals_loops_answers() {
    let book = chapter("internals/loops.md");
    let (_, exercises) = book.split_once("\n## Exercises").unwrap();
    let (questions, _) = exercises.split_once("<summary>Answers</summary>").unwrap();
    let bodies = fences(questions);
    assert_eq!(bodies.len(), 5);
    // The stated wrapper: the attribute, `api`, `names` (and `groups` for 5), a `Result`.
    let wrap = |body: &str| {
        let body: String = body.lines().map(|l| format!("    {l}\n")).collect();
        format!(
            "#[psync::graph(effects(read(get), write(delete)))]\n\
             async fn f(api: &Api, names: Vec<u64>, groups: Vec<u64>) -> Result<(), E> {{\n    \
             let mut out = Vec::new();\n{body}    Ok(())\n}}\n"
        )
    };
    let prefix = "prefetch [v = get()?], 16 at a time";
    let first = wrap(&bodies[0]);
    check(&book, &expand(&first, "f"), &[prefix]);
    check(
        &book,
        &expand(&speculate(&first, "for name in names"), "f"),
        &["prefetch [v = get()?, delete()?], 16 at a time"],
    );
    let sum = wrap(&bodies[1]);
    check(&book, &expand(&sum, "f"), &[prefix]);
    check(
        &book,
        &expand(&edit(&sum, "api.get(name)", "api.get(total)"), "f"),
        &["reads `total`, which the loop body writes"],
    );
    let guarded = expand(&wrap(&bodies[2]), "f");
    check(
        &book,
        &guarded,
        &["prefetch [__psync_g2 = get()], 16 at a time"],
    );
    expanded_agrees(&book, &guarded, "__psync_g2 = if name % 2 == 0 {");
    let fission = expand(&wrap(&bodies[3]), "f");
    check(&book, &fission, &[prefix]);
    expanded_agrees(&book, &fission, "__psync_first");
    let nested = expand(&wrap(&bodies[4]), "f");
    check(&book, &nested, &[prefix]);
    expanded_agrees(&book, &nested, "flat_map");
}

#[test]
fn loop_controls_reject_unchanged_variants() {
    let book = chapter("guide/loops.md");
    let base = listing(&book, "sizes");
    let result = expand(&base, "sizes");
    let output = result["explain"].as_str().unwrap();
    // The undeclared second lookup's refusal must not already hold for the base.
    assert!(!agrees(&book, output, "write unknown (tags)"));
    assert!(!agrees(
        &book,
        output,
        "prefetch [meta = head()?, touch()?]"
    ));
    let book = chapter("internals/loops.md");
    let carried = expand(
        "#[psync::graph(effects(read(get)))]\nasync fn f(api: &Api, names: Vec<u64>) -> Result<(), E> {\n    \
         let mut next = 0;\n    for name in names {\n        let v = api.get(next).await?;\n        next += v;\n    }\n    Ok(())\n}\n",
        "f",
    );
    assert!(!agrees(
        &book,
        carried["explain"].as_str().unwrap(),
        "prefetch [v = get()?], 16 at a time"
    ));
}

#[test]
fn concepts_clock_barrier_answer() {
    let book = chapter("guide/concepts.md");
    let source = "#[psync::graph(effects(read(one, two, three, four)))]\n\
        async fn with_clock(api: &Api) -> u32 {\n\
            let a = api.one().await;\n\
            let b = api.two().await;\n\
            let t = std::time::Instant::now();\n\
            let c = api.three().await;\n\
            let d = api.four().await;\n\
            a + b + c + d + t.elapsed().as_nanos() as u32\n\
        }\n";
    let result = expand(source, "with_clock");
    let output = result["explain"].as_str().unwrap();
    assert!(
        output.contains("barrier"),
        "clock barrier missing:\n{output}"
    );
    assert!(
        output.contains("level 0: n0 || n1"),
        "first pair missing:\n{output}"
    );
    assert!(
        output.matches("level 0: n0 || n1").count() == 2,
        "both pairs missing:\n{output}"
    );
    assert!(book.contains("Two regions, because reading the clock is a barrier"));
    assert!(book.contains("a || b") && book.contains("c || d"));
}

// Levels the book states in prose ("two levels", "level 0") rather than quoting.
fn levels(result: &Value, lines: &[&str]) {
    let output = result["explain"].as_str().unwrap();
    for line in lines {
        assert!(output.contains(line), "{line} missing:\n{output}");
    }
}

#[test]
fn concepts_edit_answers() {
    let book = chapter("guide/concepts.md");
    let page = listing(&book, "profile_page");
    let posts = edit(&page, "posts(user_id)", "posts(user.id)");
    let result = expand(&posts, "profile_page");
    check(
        &book,
        &result,
        &["n0 -> n1", "n0 -> n2", "n0 || n3", "n1 || n2"],
    );
    levels(&result, &["level 0: n0 || n3", "level 1: n1 || n2"]);
    let crossed = edit(&listing(&book, "chains"), "a1 + 10", "a1 + a2");
    let result = expand(&crossed, "chains");
    check(&book, &result, &["n0 || n1", "n2 || n3"]);
    levels(&result, &["level 0: n0 || n1", "level 1: n2 || n3"]);
    let send = edit(&listing(&book, "send_both"), "tx.send(b)", "rx.send(b)");
    let send = edit(&send, "api: &Api", "rx: &Sender<u32>, api: &Api");
    let result = expand(&send, "send_both");
    check(
        &book,
        &result,
        &["n0->n2 || n1->n3", "{write `rx` `b` (send)}"],
    );
    assert!(!result["explain"].as_str().unwrap().contains("n2 -> n3"));
}

// `independent` and `speculate` each lift one of the two edges in `app-19`.
fn account_data(book: &str, hints: &str) -> String {
    let body = fences(book)
        .into_iter()
        .find(|s| s.contains("set_account_data(KeyBackupContent"))
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with("#[psync::"))
        .collect::<Vec<_>>()
        .join("\n");
    let (first, second) = body.split_once('\n').unwrap();
    format!(
        "#[psync::graph]\nasync fn backup(&self) -> Result<(), Error> {{\n{first}\n{hints}\n{second}\nOk(())\n}}\n"
    )
}

#[test]
fn hints_answers() {
    let book = chapter("guide/hints.md");
    let pool = edit(&listing(&book, "fresh_pool"), "#[psync::fresh]", "");
    check(
        &book,
        &expand(&pool, "fresh_pool"),
        &[
            "n0 -> n1",
            "n0 -> n2",
            "n1 -> n2 (writes `pool`)",
            "n0->n1->n2",
            "(unchanged)",
        ],
    );
    let conflict = "write `self.client` `KeyBackupContent { enabled : t…` (set_account_data) vs write `self.client` `BackupDisabledContent { disabl…` (set_account_data)";
    let exit = "n0 -> n1 (may exit before `set_account_data` runs)";
    let report = |hints| expand(&account_data(&book, hints), "backup");
    let explain = |r: &Value| r["explain"].as_str().unwrap().to_owned();
    for (hints, edge) in [
        ("", conflict),
        ("#[psync::speculate]", conflict),
        ("#[psync::independent]", exit),
    ] {
        let result = report(hints);
        check(&book, &result, &[edge, "level 0: n0->n1"]);
        let other = if edge == conflict { exit } else { conflict };
        assert!(
            !explain(&result).contains(other),
            "{hints}\n{}",
            explain(&result)
        );
    }
    check(
        &book,
        &report("#[psync::independent]\n#[psync::speculate]"),
        &["level 0: n0 || n1"],
    );
}

#[test]
fn hoisting_answers() {
    let book = chapter("internals/hoisting.md");
    let (_, exercises) = book.split_once("\n## Exercises").unwrap();
    let fence = |text: &str| {
        fences(exercises)
            .into_iter()
            .find(|s| s.contains(text))
            .unwrap()
    };
    let pop = expand(&fence("log.pop()"), "f");
    check(
        &book,
        &pop,
        &[
            "__psync_h2 = log . pop () . unwrap (",
            "__psync_h3 = size()",
        ],
    );
    levels(&pop, &["level 0: n0 || n1 || n2", "level 1: n3"]);
    let pair = fence("api.extra()");
    check(
        &book,
        &expand(&pair, "f"),
        &["total = size()", "level 0: n0 || n1"],
    );
    let split = edit(
        &pair,
        "let total = api.size().await + api.extra().await;",
        "let s = api.size().await; let e = api.extra().await; let total = s + e;",
    );
    assert!(
        book.contains("let s = api.size().await; let e = api.extra().await; let total = s + e;")
    );
    levels(&expand(&split, "f"), &["level 0: n0 || n1 || n2"]);
    let tail = expand(&fence("fn h("), "h");
    check(&book, &tail, &["level 0: n0 || n1"]);
    expanded_agrees(&book, &tail, "let __psync_t1 = api.two().await;");
}

#[test]
fn per_item_target_answers() {
    let book = chapter("internals/loops.md");
    let (_, section) = book.split_once("\n### Exercises").unwrap();
    let (section, _) = section.split_once("\n## Fission").unwrap();
    let (questions, _) = section.split_once("<summary>Answers</summary>").unwrap();
    let bodies = fences(questions);
    assert_eq!(bodies.len(), 2);
    let attr = "#[psync::graph(effects(read(locate)))]";
    assert!(normalize(questions).contains(attr));
    let wrap = |attr: &str, body: &str| {
        let body: String = body.lines().map(|l| format!("        {l}\n")).collect();
        format!(
            "{attr}\nasync fn f(dir: &Path, dirs: &[PathBuf], api: &Api, names: Vec<String>) {{\n    \
             for name in names {{\n{body}    }}\n}}\n"
        )
    };
    let total = wrap(attr, &bodies[0]);
    let checked = expand(&total, "f");
    check(&book, &checked, &["16 at a time; per-item targets checked at run time"]);
    let assumed = "per-item targets assumed distinct: the path `& path` depends on `path`, computed in the body";
    assert!(!agrees(&book, checked["explain"].as_str().unwrap(), assumed));
    let located = edit(&total, "dir.join(name)", "api.locate(name).await");
    check(&book, &expand(&located, "f"), &[assumed]);
    // The exercise's declaration is what lets `locate` be prefetched at all.
    check(
        &book,
        &expand(&located.replacen(attr, "#[psync::graph]", 1), "f"),
        &["would write unknown (locate) in every iteration at once"],
    );
    let indexed = expand(&edit(&total, "dir.join(name)", "dirs[0].join(name)"), "f");
    check(&book, &indexed, &[assumed]);
    check(
        &book,
        &expand(&wrap(attr, &bodies[1]), "f"),
        &["write file `dir . join (\"total\")` (fs::write) vs read file `dir . join (name)` (fs::read_to_string), which every iteration performs"],
    );
}
