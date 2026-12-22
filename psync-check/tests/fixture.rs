//! Runs `cargo psync check` on `tests/fixtures/hidden` and checks what it finds.

// The fixture's rewrites all say `calls = read`: their helpers are declared to only read, as a
// programmer might declare them (and as psync assumed of verb-less calls before 2026-11-28).
// psync orders unclassified calls by default; the declaration is what lets them overlap, and
// `cargo psync check` is what finds the declarations that the callees' bodies contradict.
use psync_check::{CrateFindings, Severity};
use std::path::Path;
use std::process::Command;

#[test]
fn finds_effects_hidden_in_callees() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hidden");
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fixture-hidden");
    // Re-check from scratch: cargo does not re-run the driver on unchanged crates.
    let _ = std::fs::remove_dir_all(target.join("psync"));
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-psync"))
        .args(["psync", "check", "--notes"])
        .current_dir(&fixture)
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .expect("run cargo psync");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");

    let crates: Vec<CrateFindings> = psync_check::read_all(&target.join("psync").join("findings"));
    let app = crates
        .iter()
        .find(|c| c.crate_name == "app")
        .expect("app was checked");
    // P5: every region the macro changed runs, as compiled, the schedule it planned.
    assert!(
        !app.findings.iter().any(|f| f.kind == "cert-mismatch"),
        "{:#?}",
        app.findings
    );
    assert_eq!(app.validated_regions, 33, "regions validated without facts");
    // The book's "What the facts change" quotes this run's counts.
    let chapter = facts_chapter();
    let warned: Vec<(&str, &str)> = crates
        .iter()
        .flat_map(|c| c.findings.iter().map(move |f| (c, f)))
        .filter(|(_, f)| f.severity == Severity::Warning)
        .map(|(c, f)| (c.crate_name.as_str(), f.function.as_str()))
        .collect();
    let functions: std::collections::BTreeSet<_> = warned.iter().collect();
    assert_eq!(
        (chapter.warnings, chapter.functions),
        (warned.len(), functions.len()),
        "book/src/safety/facts.md: warnings and functions without facts"
    );
    // A `thread_local!` read or written in a job that runs on a pool thread, not in the first
    // job: `nested`'s second `enter` bumps a pool thread's `DEPTH`, not the caller's.
    let thread: Vec<&str> = app
        .findings
        .iter()
        .filter(|f| f.kind == "thread")
        .map(|f| f.function.as_str())
        .collect();
    assert_eq!(
        thread,
        ["nested", "threads::thread_cache"],
        "{:#?}",
        app.findings
    );
    // The dependence graphs: which calls run only on some branch.
    let graphs: Vec<psync_check::pdg::CratePdg> =
        psync_check::read_all(&target.join("psync").join("pdg"));
    let graph = graphs
        .iter()
        .find(|c| c.crate_name == "app")
        .expect("app's graphs");
    let text: String = graph
        .functions
        .iter()
        .map(psync_check::pdg::render)
        .collect();
    // The lines of one body's graph.
    let body = |name: &str| -> Vec<&str> {
        text.lines()
            .skip_while(|l| *l != name)
            .skip(1)
            .take_while(|l| l.starts_with("  "))
            .collect()
    };
    let find = |lines: &[&str], what: &str| -> String {
        lines
            .iter()
            .find(|l| l.contains(what))
            .unwrap_or_else(|| panic!("no `{what}` in {lines:#?}\n{text}"))
            .to_string()
    };
    // In `guarded` (not rewritten), what follows the read runs only when its `?` did not leave,
    // and the write only when `n > 3` (a guard of the `if`, so through it also of the `?`).
    let guarded = body("guarded::{closure#0}");
    let read = find(&guarded, "call std::fs::read_to_string");
    let read_block = read.split_whitespace().next().unwrap().to_string();
    let after_ok = format!("`?` on {read_block}) = ok");
    assert!(
        find(&guarded, "call ready").contains(&after_ok),
        "{guarded:#?}"
    );
    assert!(find(&guarded, "await").contains(&after_ok), "{guarded:#?}");
    // The `if` tests `n`, computed from what the read returned.
    let write = find(&guarded, "call std::fs::write");
    assert!(
        write.contains(&format!(", if on {read_block}) = true")),
        "{guarded:#?}"
    );
    // In `chained`, the read's result reaches the write across the await; `ready` uses nothing.
    let chained = body("chained::{closure#0}");
    let read = find(&chained, "call std::fs::read_to_string");
    let read_block = read.split_whitespace().next().unwrap().to_string();
    assert!(
        find(&chained, "call std::fs::write").contains(&format!("uses {read_block}")),
        "{chained:#?}"
    );
    assert!(
        !find(&chained, "call ready").contains("uses"),
        "{chained:#?}"
    );
    // Loop summaries: the `for` loop runs once per item of the slice and holds the read and the
    // write; it is left when the items run out, at either `?`, and at the `break`. The `while`
    // loop runs until its condition is false.
    let backup = body("backup_each::{closure#0}");
    let read = find(&backup, "call std::fs::read_to_string");
    let write = find(&backup, "call std::fs::write");
    let block = |l: &str| l.split_whitespace().next().unwrap().to_string();
    let per_item = find(
        &backup,
        "runs once per item of `std::slice::Iter<'_, std::string::String>`",
    );
    assert!(
        per_item.contains(&format!(": {}, {};", block(&read), block(&write))),
        "{per_item}"
    );
    assert!(
        per_item.contains("= None") && per_item.contains("= exits") && per_item.contains("= true"),
        "{per_item}"
    );
    let until = find(&backup, "runs until a branch leaves it");
    assert!(
        until.contains("leaves at") && until.ends_with("= false"),
        "{until}"
    );
    assert!(find(&backup, "call ready").contains("= true"));

    // A `select!` in the code: the two `fetch` calls build its futures before the await; the two
    // `keep` calls are its handlers, and run only after it.
    let race = body("race::first_of::{closure#0}");
    let select = find(&race, "select! b");
    let blocks_of = |what: &str| -> Vec<String> {
        race.iter()
            .filter(|l| l.contains(what))
            .map(|l| l.split_whitespace().next().unwrap().to_string())
            .collect()
    };
    let (fetches, keeps) = (blocks_of("call race::fetch"), blocks_of("call race::keep"));
    assert_eq!((fetches.len(), keeps.len()), (2, 2), "{race:#?}");
    assert!(
        select.contains(&format!("futures {}, {};", fetches[0], fetches[1]))
            || select.contains(&format!("futures {}, {};", fetches[1], fetches[0])),
        "{select}"
    );
    for k in &keeps {
        assert!(
            select.contains(k.as_str()) && select.contains("handlers"),
            "{select}"
        );
    }
    assert!(select.contains("the first to finish wins"), "{select}");

    // Entry points: axum's routes (named downstream, by `.route`) and actix-web's resource
    // (upstream, by `Resource::new`); the closure handler is named as its graph is.
    let entries: Vec<String> = graph
        .entries
        .iter()
        .map(psync_check::pdg::render_entry)
        .collect();
    for want in [
        "axum get /users -> routes::list_users (",
        "axum post /users -> routes::create_user (",
        "axum get /health -> routes::app::{closure#0} (",
        "actix_web to /items -> routes::list_items (",
    ] {
        assert!(
            entries.iter().any(|e| e.starts_with(want)),
            "{want}\n{entries:#?}"
        );
    }
    // What one request to `/users` runs: the handler's graph, then `load`'s, which it calls.
    let from = Command::new(env!("CARGO_BIN_EXE_cargo-psync"))
        .args(["psync", "pdg", "--from", "routes::list_users"])
        .current_dir(&fixture)
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .expect("run cargo psync pdg --from");
    let from = String::from_utf8_lossy(&from.stdout);
    assert!(
        from.contains("routes::list_users::{closure#0}")
            && from.contains("routes::load::{closure#0}")
            && !from.contains("create_user"),
        "{from}"
    );

    // The macro's joins: `keep_both`'s two awaits run as one join of two async blocks, and
    // `stash_both`'s two statements as jobs on threads.
    assert!(
        text.contains("join 1: keep_both::{closure#0}::{closure#0} (statement 0) || keep_both::{closure#0}::{closure#1} (statement 1)"),
        "{text}"
    );
    assert!(
        text.contains("stash_both::{closure#0} (statement 0, thread) || stash_both::{closure#1} (statement 1, thread)"),
        "{text}"
    );
    // `keep` writes its first parameter after an await; each caller's write names its file.
    let keep = body("keep::{closure#0}");
    assert!(
        find(&keep, "call std::fs::write").contains("write file (parameter 0)"),
        "{keep:#?}"
    );
    assert!(
        text.contains("call keep  [write file \"y.json\"]"),
        "{text}"
    );
    // Awaits are points of their own, not branches: nothing depends on the poll loop.
    assert!(!text.contains("`Poll`"), "{text}");
    let at = |kind: &str, line: &str| {
        app.findings
            .iter()
            .any(|f| f.kind == kind && f.location.contains(line))
    };
    // `warm` writes the file `load` reads, behind a name with no verb.
    assert!(at("conflict", "lib.rs:24"), "{:#?}", app.findings);
    // `get_token` writes although its name reads, after a `?`.
    assert!(at("speculative-write", "lib.rs:43"), "{:#?}", app.findings);
    // A dependency's `stamp` writes; its summary came from compiling `helpers`.
    assert!(
        app.findings
            .iter()
            .any(|f| f.kind == "loop-speculative-write" && f.message.contains("helpers::stamp")),
        "{:#?}",
        app.findings
    );
    // Two chains share a `RefCell`.
    assert!(
        app.findings
            .iter()
            .any(|f| f.kind == "interior-mutability" && f.severity == Severity::Note)
    );
    // Hidden state touched by two chains of one level is a warning: the `RefCell` behind `log` in
    // `shared`, a static atomic, a static `Mutex`, a `thread_local!`, and a `Mutex` behind a
    // reference. Two different statics, and a static marked `#[psync::observed]`, are not.
    for function in ["shared", "counted", "journaled", "nested", "appended"] {
        assert!(
            app.findings.iter().any(|f| f.kind == "shared-state"
                && f.function == function
                && f.severity == Severity::Warning),
            "{function}: {:#?}",
            app.findings
        );
    }
    assert!(
        app.findings
            .iter()
            .any(|f| f.function == "counted" && f.message.contains("state `app::HITS`")),
        "{:#?}",
        app.findings
    );
    assert!(
        app.findings
            .iter()
            .any(|f| f.function == "nested" && f.message.contains("state `app::DEPTH`")),
        "{:#?}",
        app.findings
    );
    for function in ["hit_and_miss", "probed"] {
        assert!(
            !app.findings
                .iter()
                .any(|f| f.function == function && f.severity == Severity::Warning),
            "{function}: {:#?}",
            app.findings
        );
    }
    // A `dyn Store` whose implementation writes the file the next call reads: resolved by the
    // link step over every implementation in the build, then checked in a second pass.
    assert!(at("conflict", "lib.rs:111"), "{:#?}", app.findings);
    // `visit` writes `walk.log` through the mutual recursion with `walk`, although `walk` was
    // summarized first (for `walk_then_read`): summaries are fixed points over call cycles.
    assert!(
        app.findings.iter().any(|f| f.kind == "conflict"
            && f.function == "tour"
            && f.message.contains("visit -> walk -> std::fs::write")),
        "{:#?}",
        app.findings
    );
    // `fs::copy` writes its second path, which the next statement reads.
    assert!(
        app.findings.iter().any(|f| f.kind == "conflict"
            && f.function == "release"
            && f.message.contains("write file \"site.html\"")),
        "{:#?}",
        app.findings
    );
    // A callee that may panic is an exit: the write after it is speculative.
    assert!(
        app.findings.iter().any(|f| f.kind == "speculative-write"
            && f.function == "boot"
            && f.message.contains("may panic")),
        "{:#?}",
        app.findings
    );
    // `sizes` reads through two free functions declared `calls = read`: no effect conflicts,
    // but they are unnamed services run at once, so a P11a note and nothing else.
    let sizes: Vec<_> = app
        .findings
        .iter()
        .filter(|f| f.function == "sizes")
        .collect();
    assert!(
        sizes.len() == 1
            && sizes[0].kind == "shared-world"
            && sizes[0].severity == Severity::Note
            && sizes[0]
                .message
                .contains("calls on unnamed services (1 pair(s)) run at once"),
        "{sizes:#?}"
    );
    // Differently spelled paths may name one file (a link, `..`), and no gate compares a callee's
    // own file: `walk_then_read`, `stash_both`, `stash_tail` and `keep_both` conflict unless
    // `psync.toml` declares `files = "distinct"` (`check_and_certificates_agree_on_files`).
    let may_alias = |function: &str| {
        app.findings.iter().any(|f| {
            f.kind == "conflict"
                && f.function == function
                && f.message.contains("may name one file")
        })
    };
    for function in ["walk_then_read", "stash_both", "stash_tail", "keep_both"] {
        assert!(may_alias(function), "{function}: {:#?}", app.findings);
    }
    // `stash` writes the file it is given: the same file twice conflicts.
    assert!(
        app.findings
            .iter()
            .any(|f| f.kind == "conflict" && f.function == "stash_same"),
        "{:#?}",
        app.findings
    );
    // The same through two async chains' CPU tails: a tail's effects are its chain's.
    assert!(
        app.findings
            .iter()
            .any(|f| f.kind == "conflict" && f.function.ends_with("stash_same_tails")),
        "{:#?}",
        app.findings
    );
    // A gate compares `src` and `dst` at run time: not a conflict. A helper's file write next to
    // it is not compared, and still is.
    assert!(
        !app.findings
            .iter()
            .any(|f| f.function.ends_with("read_then_write")),
        "{:#?}",
        app.findings
    );
    assert!(
        app.findings
            .iter()
            .any(|f| f.kind == "conflict" && f.function.ends_with("read_then_log")),
        "{:#?}",
        app.findings
    );
    // An exit after the other chain's write, in program order, is no speculation.
    assert!(
        !app.findings
            .iter()
            .any(|f| f.function == "stash_tail" && f.kind == "speculative-write"),
        "{:#?}",
        app.findings
    );
    // The same through an `async fn`, whose parameters live in its coroutine.
    assert!(
        app.findings
            .iter()
            .any(|f| f.kind == "conflict" && f.function == "keep_same"),
        "{:#?}",
        app.findings
    );
    assert!(stderr.contains("concurrent level(s)"));

    // A second run finds nothing to recompile. Its findings must still be the same, and
    // `--deny` must still fail: they persist per crate across runs.
    let summary = |stderr: &str| {
        stderr
            .lines()
            .rev()
            .find(|l| l.starts_with("psync check:"))
            .map(str::to_string)
    };
    let again = Command::new(env!("CARGO_BIN_EXE_cargo-psync"))
        .args(["psync", "check", "--notes", "--deny"])
        .current_dir(&fixture)
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .expect("run cargo psync again");
    let again_stderr = String::from_utf8_lossy(&again.stderr);
    assert_eq!(summary(&again_stderr), summary(&stderr), "{again_stderr}");
    assert!(
        !again.status.success(),
        "--deny passed on a cached run: {again_stderr}"
    );

    // With the compiler's facts, the macro schedules safely by itself and gains concurrency
    // where names were too pessimistic.
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-psync"))
        .args(["psync", "check", "--facts"])
        .current_dir(&fixture)
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .expect("run cargo psync check --facts");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let crates: Vec<CrateFindings> = psync_check::read_all(&target.join("psync").join("findings"));
    let app = crates
        .iter()
        .find(|c| c.crate_name == "app")
        .expect("app was checked");
    // With the facts, fewer regions change, and each that does still runs its plan.
    assert!(
        !app.findings.iter().any(|f| f.kind == "cert-mismatch"),
        "{:#?}",
        app.findings
    );
    assert_eq!(app.validated_regions, 16, "regions validated with facts");
    // Two async chains' CPU tails write one file: with facts the second write waits for the
    // first, and the chains' awaits still overlap, so the region still changes.
    assert!(
        app.functions.contains_key("tails::stash_same_tails"),
        "{:?}",
        app.functions
    );
    assert!(
        app.findings.iter().all(|f| f.severity != Severity::Warning),
        "{:#?}",
        app.findings
    );
    // `warm`/`load`, `check`/`get_token` and `checkpoint`/`inspect_db` now run in order; the
    // loop whose prefix writes is no longer prefetched.
    let in_order = [
        "start",
        "login",
        "snapshot",
        "sync_dirs",
        "tour",
        "release",
        "boot",
        "stash_same",
        "keep_same",
        "shared",
        "counted",
        "journaled",
        "nested",
        "appended",
    ];
    // A call that reaches a `thread_local!` stays on the calling thread.
    for sequential in ["threads::thread_cache", "threads::thread_cache_first"] {
        assert!(
            !app.functions.contains_key(sequential),
            "{sequential}: {:?}",
            app.functions
        );
    }
    for sequential in in_order {
        assert!(
            !app.functions.contains_key(sequential),
            "{:?}",
            app.functions
        );
    }
    // RFC 9110 in the facts: two literal GETs overlap; a POST set through the builder, a method
    // from a variable, and a GET handed to another task over a channel stay in order.
    assert_eq!(
        app.functions.get("requests::two_gets"),
        Some(&(1, 0)),
        "{:?}",
        app.functions
    );
    for sequential in ["requests::posted", "requests::chosen", "requests::queued"] {
        assert!(
            !app.functions.contains_key(sequential),
            "{sequential}: {:?}",
            app.functions
        );
    }
    // `create_view` only reads: its two calls now overlap.
    assert_eq!(
        app.functions.get("views"),
        Some(&(1, 0)),
        "{:?}",
        app.functions
    );
    // Each `stash` writes the file passed to it: the two different files overlap.
    assert_eq!(
        app.functions.get("stash_both"),
        Some(&(1, 0)),
        "{:?}",
        app.functions
    );
    assert_eq!(
        app.functions.get("keep_both"),
        Some(&(1, 0)),
        "{:?}",
        app.functions
    );
    // Different statics, and observed state, keep the two calls side by side.
    for parallel in ["hit_and_miss", "probed"] {
        assert_eq!(
            app.functions.get(parallel),
            Some(&(1, 0)),
            "{parallel}: {:?}",
            app.functions
        );
    }
    assert!(stderr.contains("with compiler facts"));
    // The book names the same functions, and as many as it says.
    let sorted = |v: &[&str]| {
        let mut v: Vec<String> = v.iter().map(|s| s.to_string()).collect();
        v.sort();
        v
    };
    let concurrent = [
        "views",
        "stash_both",
        "keep_both",
        "hit_and_miss",
        "probed",
        "two_gets",
    ];
    // The book names `requests`' and `threads`' functions bare; they are checked above by their
    // paths.
    let in_order: Vec<&str> = in_order
        .iter()
        .copied()
        .chain([
            "posted",
            "chosen",
            "queued",
            "thread_cache",
            "thread_cache_first",
        ])
        .collect();
    assert_eq!(
        sorted(
            &chapter
                .in_order
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
        ),
        sorted(&in_order),
        "book/src/safety/facts.md: kept in order"
    );
    assert_eq!(
        sorted(
            &chapter
                .concurrent
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
        ),
        sorted(&concurrent),
        "book/src/safety/facts.md: gain concurrency"
    );
}

/// What `book/src/safety/facts.md` says the fixture gives: the paragraph that begins "The test
/// fixture shows all of it". The warnings and functions without facts (`reports N warnings in M
/// functions`), and, with facts, the functions "kept in order" and those that "gain concurrency":
/// the names in backticks outside parentheses, after a colon, whose number the sentence's first
/// word says (`Fourteen functions are kept in order: ..`).
struct FactsChapter {
    warnings: usize,
    functions: usize,
    in_order: Vec<String>,
    concurrent: Vec<String>,
}

fn facts_chapter() -> FactsChapter {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../book/src/safety/facts.md");
    let text = std::fs::read_to_string(&path).expect("book/src/safety/facts.md");
    let start = text
        .find("The test fixture shows all of it.")
        .expect("the fixture paragraph");
    let paragraph = text[start..].split("\n\n").next().unwrap_or_default();
    let words: Vec<&str> = paragraph.split_whitespace().collect();
    let flat = words.join(" ");
    let number_after = |key: &str| -> usize {
        let at = flat
            .find(key)
            .unwrap_or_else(|| panic!("`{key}` in: {flat}"))
            + key.len();
        flat[at..]
            .split(' ')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("a number after `{key}`"))
    };
    let warnings = number_after("reports ");
    let functions = number_after(" warnings in ");
    // Names in backticks, outside parentheses.
    let named = |part: &str| -> Vec<String> {
        let (mut depth, mut out, mut cur, mut inside) = (0, Vec::new(), String::new(), false);
        for ch in part.chars() {
            match ch {
                '(' if !inside => depth += 1,
                ')' if !inside => depth -= 1,
                '`' if depth == 0 => {
                    if inside {
                        out.push(std::mem::take(&mut cur));
                    }
                    inside = !inside;
                }
                c if inside && depth == 0 => cur.push(c),
                _ => {}
            }
        }
        out
    };
    const NUMBERS: [&str; 21] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
    ];
    let list = |key: &str| -> Vec<String> {
        let sentence = flat
            .split(". ")
            .find(|s| s.contains(key))
            .unwrap_or_else(|| panic!("a sentence with `{key}`"));
        let (head, names) = sentence.split_once(':').expect("a colon");
        let first = head.split(' ').next().unwrap_or_default().to_lowercase();
        let said = NUMBERS
            .iter()
            .position(|n| *n == first)
            .unwrap_or_else(|| panic!("a number word at the start of: {sentence}"));
        let names = named(names);
        assert_eq!(said, names.len(), "the count in: {sentence}");
        names
    };
    FactsChapter {
        warnings,
        functions,
        in_order: list("kept in order:"),
        concurrent: list("gain concurrency:"),
    }
}

/// Copies `dir` to `to`, without its `target` directory.
fn copy_dir(dir: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("create");
    for entry in std::fs::read_dir(dir).expect("read fixture") {
        let entry = entry.expect("entry");
        let (from, dest) = (entry.path(), to.join(entry.file_name()));
        if entry.file_name() == "target" {
            continue;
        }
        if from.is_dir() {
            copy_dir(&from, &dest);
        } else {
            std::fs::copy(&from, &dest).expect("copy");
        }
    }
}

/// A copy of the fixture in `name`, pointed at psync and the pinned toolchain, and a way to run
/// `cargo psync COMMAND` in it: `(succeeded, stderr)`.
fn fixture_copy(name: &str) -> (std::path::PathBuf, impl Fn(&[&str]) -> (bool, String)) {
    fixture_copy_of("hidden", name)
}

/// A copy of `tests/fixtures/{fixture}` in `name`, to edit, and a runner of `cargo psync` in it.
fn fixture_copy_of(
    fixture: &str,
    name: &str,
) -> (std::path::PathBuf, impl Fn(&[&str]) -> (bool, String)) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&work);
    copy_dir(&root.join("tests/fixtures").join(fixture), &work);
    let manifest = work.join("app/Cargo.toml");
    let text = std::fs::read_to_string(&manifest).expect("manifest");
    let psync = root.parent().expect("repository").display().to_string();
    std::fs::write(&manifest, text.replace("../../../../..", &psync)).expect("manifest");
    std::fs::copy(
        root.join("rust-toolchain.toml"),
        work.join("rust-toolchain.toml"),
    )
    .expect("toolchain");
    let dir = work.clone();
    let run = move |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_cargo-psync"))
            .arg("psync")
            .args(args)
            .current_dir(&dir)
            .env("CARGO_TARGET_DIR", dir.join("target"))
            // CI sets `CARGO_TERM_COLOR=always`, which puts escape codes inside `note: ..`.
            .env("CARGO_TERM_COLOR", "never")
            .output()
            .expect("run cargo psync");
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        (output.status.success(), stderr)
    };
    (work, run)
}

/// `cargo psync check` takes a helper's write to the path a statement passes it as gated
/// (`Effect::passed`). That rests on the macro: with the facts, it keys a run-time gate on the
/// call's argument. Here the gate is run: `log_twice` calls `log`, which writes the path it is
/// given, on one file under two names (a symlink, `a/../a/x`), and the two calls must run in
/// order; on two files they overlap.
#[cfg(unix)]
#[test]
fn passed_paths_are_gated_at_run_time() {
    let (work, run) = fixture_copy("fixture-passed");
    let (ok, stderr) = run(&["build", "-p", "app", "--example", "passed"]);
    assert!(ok, "{stderr}");
    // The macro's own account, with the facts: one pair compared at run time.
    let explained: Vec<&str> = stderr
        .split("psync::graph `")
        .filter(|s| s.starts_with("log_twice`"))
        .collect();
    assert!(
        explained
            .iter()
            .any(|s| s.contains("targets compared at run time: 1 pair(s)")),
        "{stderr}"
    );
    // And the checker's, at compile time: with the facts, the two calls are concurrent, and the
    // pair is gated, by a marker on a condition that compares at least one pair, so no warning.
    // A gate that compared nothing could not be built (`gates::Compared`), and a marker that
    // claims zero pairs is ignored: either way this fails before anything runs.
    let crates: Vec<CrateFindings> =
        psync_check::read_all(&work.join("target").join("psync").join("findings"));
    let app = crates
        .iter()
        .find(|c| c.crate_name == "app")
        .expect("app was checked");
    assert_eq!(
        app.functions.get("passed::log_twice"),
        Some(&(1, 0)),
        "{:?}",
        app.functions
    );
    assert!(
        !app.findings
            .iter()
            .any(|f| f.function == "passed::log_twice" && f.severity == Severity::Warning),
        "{:#?}",
        app.findings
    );
    let dir = work.join("run");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("run directory");
    let output = Command::new(work.join("target/debug/examples/passed"))
        .arg(&dir)
        .output()
        .expect("run the example");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let case = |name: &str| {
        stdout
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{name} ")))
            .unwrap_or_else(|| panic!("{name}: {stdout}"))
            .to_string()
    };
    // Two files: the calls overlap, and each file gets its line.
    assert_eq!(case("distinct"), "peak=2 text=1|2", "{stdout}");
    // One file, two names: the second call waits, and neither line is lost.
    assert_eq!(case("symlink"), "peak=1 text=12|", "{stdout}");
    assert_eq!(case("dotdot"), "peak=1 text=12|", "{stdout}");
}

/// Two reads of one service, overlapped: a note, and under `consistency = "strict"` an error.
#[test]
fn strict_consistency_fails_check_on_unchecked_overlap() {
    let (work, run) = fixture_copy("fixture-strict");
    let lib = work.join("app/src/lib.rs");
    let mut source = std::fs::read_to_string(&lib).expect("source");
    source += r#"
pub struct Remote;
impl Remote {
    pub async fn get(&self, _key: &str) -> u64 {
        0
    }
}

#[psync::graph]
pub async fn two_reads(kv: &Remote) -> u64 {
    let a = kv.get("a").await;
    let b = kv.get("b").await;
    a + b
}
"#;
    std::fs::write(&lib, source).expect("source");
    // Present from the start: cargo rebuilds when a `psync.toml` the macro saw changes.
    let toml = work.join("app/psync.toml");
    std::fs::write(&toml, "# consistency = \"strict\"\n").expect("toml");
    let (ok, notes) = run(&["check", "--notes"]);
    assert!(ok, "{notes}");
    assert!(notes.contains("note: calls on `kv` run at once"), "{notes}");
    std::fs::write(&toml, "consistency = \"strict\"\n").expect("toml");
    let (ok, strict) = run(&["check"]);
    assert!(!ok, "{strict}");
    assert!(
        strict.contains("error: calls on `kv` run at once"),
        "{strict}"
    );
    assert!(strict.contains("two_reads"), "{strict}");
}

/// `cargo psync cert` (P1) certifies each region of a crate on its own: a region whose calls
/// the compiler's facts decide is certified, one whose calls only their names decide is not, even
/// though its certificate checks, and a prefetched loop is not in the modelled language yet.
#[test]
fn cert_lists_each_region() {
    let (work, run) = fixture_copy("fixture-cert");
    let (ok, stderr) = run(&["cert"]);
    // The fixture plants unsafe schedules: those exit with status 1.
    assert!(!ok, "{stderr}");
    assert!(stderr.contains("psync cert: "), "{stderr}");
    let dir = work.join("target/psync/cert");
    let table = std::fs::read_to_string(dir.join("table.tsv")).expect("table");
    let row = |file: &str, function: &str| -> String {
        table
            .lines()
            .find(|l| {
                let cols: Vec<&str> = l.split('\t').collect();
                cols[0].ends_with(file) && cols[1] == function
            })
            .unwrap_or_else(|| panic!("no row for {function}:\n{table}"))
            .rsplit('\t')
            .next()
            .unwrap()
            .to_string()
    };
    // Each certified row says what it rests on: `peek_both` declares `calls = read`, `probed`
    // declares nothing and its facts use no shipped premise. Mutant: dropping `declared` from the
    // rows reports every certificate as resting on the compiler's facts alone.
    assert_eq!(
        row("exit_at.rs", "peek_both"),
        "certified: safe, resting on declarations or shipped premises"
    );
    assert_eq!(
        row("lib.rs", "probed"),
        "certified: safe but for observed state, from the compiler's facts alone"
    );
    assert_eq!(
        row("guessed.rs", "both"),
        "not certified: guessed: fetch_left (line 18), fetch_right (line 19)"
    );
    // A user's method on a value a user's function built from psync's hoisted binding is the
    // user's, and a guess decides it. Mutant: taking any method whose receiver mentions a
    // `__psync` binding as psync's own drops `commit` from this list.
    assert_eq!(
        row("guessed.rs", "committed"),
        "not certified: guessed: fetch_left (line 48), fetch_right (line 49), \
         commit (no complete fact) (line 49)"
    );
    // HTTP by RFC 9110: two literal GETs are reads, and the certificate says it rests on that.
    // A POST through the builder, a method from a variable and a send to another task are ordered
    // writes, so the schedule the names gave (`fetch` reads) is refuted. Mutant: without the
    // driver's rules, the requests had no effects and all four certified.
    assert_eq!(
        row("requests.rs", "two_gets"),
        "certified: safe, resting on declarations or shipped premises"
    );
    for unsafe_ in ["posted", "chosen", "queued"] {
        assert_eq!(
            row("requests.rs", unsafe_),
            "unsafe: psync's schedule is not equivalent (check = false)"
        );
    }
    let lean = std::fs::read_to_string(dir.join("Certs.lean")).expect("certificates");
    let premise_of = |function: &str| {
        let start = lean
            .find(&format!("requests.rs: `{function}`"))
            .unwrap_or_else(|| panic!("{function}'s certificate"));
        let end = start + lean[start..].find("-/").expect("its comment's end");
        lean[start..end].contains("RFC 9110, trusted and not checked")
    };
    assert!(premise_of("two_gets") && premise_of("queued"), "{lean}");
    assert!(!premise_of("posted") && !premise_of("chosen"), "{lean}");
    assert!(
        row("lib.rs", "stash_both").starts_with("unsafe:"),
        "{table}"
    );
    // Untested here: the certificates' premise says so.
    let lean = std::fs::read_to_string(dir.join("Certs.lean")).expect("certificates");
    assert!(
        lean.contains("plan = run is not tested for this crate"),
        "{lean}"
    );
}

#[test]
fn fix_inserts_seq_hints_until_clean() {
    let (work, run) = fixture_copy("fixture-fix");
    let run = |command: &str| run(&[command]).1;
    let fixed = run("fix");
    assert!(
        fixed.contains("inserted 24 `#[psync::seq]` hint(s) in 4 file(s)"),
        "{fixed}"
    );
    let source = std::fs::read_to_string(work.join("app/src/lib.rs")).expect("source");
    assert_eq!(source.matches("#[psync::seq]").count(), 19);
    // The other three: a POST through the builder, a method from a variable, a send to another
    // task. Each is an ordered write the compiler's facts find, whatever the callee's name says.
    let requests = std::fs::read_to_string(work.join("app/src/requests.rs")).expect("source");
    assert_eq!(requests.matches("#[psync::seq]").count(), 3, "{requests}");
    assert!(
        source.contains("#[psync::seq]\n    for d in dirs"),
        "{source}"
    );
    let checked = run("check");
    assert!(checked.contains("0 warning(s)"), "{checked}");
}

/// `cargo psync check` and the certificates decide every certified fixture function alike: by
/// default differently spelled paths may name one file, and under `files = "distinct"` they
/// name two. A function is unsafe for the check when it gets a warning, and for `psync-cert`
/// when its certificate is refuted (`cN_rejected`, or `cN_files_distinct_rejected`).
#[test]
fn check_and_certificates_agree_on_files() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("repository");
    // The premise holds only where it is declared and `consistency = "strict"` does not refuse it.
    let modes = [
        ("fixture-alias", "# files = \"distinct\"\n", false),
        ("fixture-distinct", "files = \"distinct\"\n", true),
        (
            "fixture-distinct-strict",
            "consistency = \"strict\"\nfiles = \"distinct\"\n",
            false,
        ),
    ];
    for (name, toml, distinct) in modes {
        let (work, run) = fixture_copy(name);
        // Present from the start: cargo rebuilds when a `psync.toml` the macro saw changes.
        std::fs::write(work.join("app/psync.toml"), toml).expect("toml");
        let (_, out) = run(&["check", "--notes"]);
        assert_eq!(
            out.contains("relies on: distinct paths name distinct files"),
            distinct,
            "{toml}{out}"
        );
        let crates: Vec<CrateFindings> = psync_check::read_all(&work.join("target/psync/findings"));
        let app = crates.iter().find(|c| c.crate_name == "app").expect("app");
        let warned = |f: &str| {
            app.findings.iter().any(|x| {
                // Other clients (premise P11a) are not about files.
                x.function.rsplit("::").next() == Some(f)
                    && x.severity == Severity::Warning
                    && x.kind != "shared-world"
            })
        };
        if toml.starts_with("consistency") {
            // The macro reads `psync.toml` too and orders more, so there is no certificate of
            // this build to compare; the premise is refused: what relied on it is warned again.
            for f in ["walk_then_read", "stash_both", "keep_both", "stash_tail"] {
                assert!(warned(f), "{f}: {out}");
            }
            continue;
        }
        let lib = work.join("app/src/lib.rs");
        let cert = Command::new(env!("CARGO"))
            .args([
                "run",
                "-q",
                "-p",
                "psync-graph",
                "--features",
                "cli",
                "--bin",
                "psync-cert",
                "--",
            ])
            .arg("--validated")
            .arg(work.join("target/psync/validated.tsv"))
            .arg("--facts")
            .arg(work.join("target/psync/facts.tsv"))
            .arg("--expect-unsafe")
            .arg(&work)
            .arg(&lib)
            .current_dir(root)
            .env(
                "CARGO_TARGET_DIR",
                Path::new(env!("CARGO_TARGET_TMPDIR")).join("psync-cert"),
            )
            .output()
            .expect("run psync-cert");
        let lean = String::from_utf8_lossy(&cert.stdout);
        assert!(
            cert.status.success(),
            "{}",
            String::from_utf8_lossy(&cert.stderr)
        );
        // Each certificate: its function, and whether the verdict that applies refutes it.
        let mut differ = Vec::new();
        let mut certified = 0;
        for block in lean.split("\n/-- ").filter(|b| b.contains(" : Cert where")) {
            let Some(name) = block.split('`').nth(1) else {
                continue;
            };
            let Some(id) = block.split("def ").nth(1).and_then(|d| d.split(' ').next()) else {
                continue;
            };
            if id.ends_with("_files_distinct") {
                continue;
            }
            certified += 1;
            let premise = format!("theorem {id}_files_distinct_");
            let refuted = if distinct && lean.contains(&premise) {
                lean.contains(&format!("theorem {id}_files_distinct_rejected "))
            } else {
                lean.contains(&format!("theorem {id}_rejected "))
            };
            if refuted != warned(name) {
                differ.push(format!(
                    "{name} ({id}): certificate refuted {refuted}, check warns {}",
                    warned(name)
                ));
            }
        }
        assert!(certified > 20, "{lean}");
        assert!(differ.is_empty(), "{toml}{}", differ.join("\n"));
    }
}

/// P3: the prefixes of a prefetched loop run at once, so one that writes an object that is the
/// same for every item (here a constant file, hidden in a callee whose name reads) races with
/// itself. One that writes its own item's file does not.
#[test]
fn loop_prefixes_that_write_one_object_conflict() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/loops");
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fixture-loops");
    let _ = std::fs::remove_dir_all(target.join("psync"));
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-psync"))
        .args(["psync", "check"])
        .current_dir(&fixture)
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .expect("run cargo psync");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let crates: Vec<CrateFindings> = psync_check::read_all(&target.join("psync").join("findings"));
    let looper = crates
        .iter()
        .find(|c| c.crate_name == "looper")
        .expect("looper was checked");
    let conflicts: Vec<_> = looper
        .findings
        .iter()
        .filter(|f| f.kind == "loop-prefix-conflict")
        .collect();
    assert!(
        conflicts
            .iter()
            .any(|f| f.function.ends_with("total_sizes") && f.message.contains("sizes.log")),
        "{:#?}",
        looper.findings
    );
    // A `RefCell` every item's prefix reaches through the same captured reference.
    assert!(
        conflicts.iter().any(|f| f.function.ends_with("lengths")),
        "{:#?}",
        looper.findings
    );
    assert!(
        !conflicts.iter().any(|f| f.function.ends_with("touch_all")),
        "{:#?}",
        looper.findings
    );
    // P5 for loops: a loop whose code runs its plan, written out by hand, is validated.
    assert!(
        !looper.findings.iter().any(|f| f.kind == "cert-mismatch"),
        "{:#?}",
        looper.findings
    );
    let kept = looper
        .validated
        .iter()
        .any(|v| v.function == "plan_kept" && v.plan == "loop prefix 2 rest 1 exits none");
    assert!(kept, "{:#?}", looper.validated); // A streamed loop (`#[psync::stream]`): its rests run as its prefixes finish, from a join
    // that yields in order; the code still runs the plan.
    let streamed = looper.validated.iter().any(|v| {
        v.function.ends_with("streamed_lengths")
            && v.plan == "loop prefix 1 rest 1 exits none streamed"
    });
    assert!(streamed, "{:#?}", looper.validated);
}

/// Which crates the driver reads as published libraries. Reading the user's code as one drops
/// effects (library summaries keep no hidden state), so only a crate cargo marks as external is
/// one, whatever the paths. Under a non-default `CARGO_HOME` (the corpus's warm cache, where a
/// path test missed every dependency), `itoa` from crates.io is a library; `helper`, a path
/// dependency outside the workspace, is not; nor is the user's crate, though it sits under
/// `.cargo/registry/src/`. Mutant: the old rule (`/.cargo/registry/` in the path) gets the first
/// and the last wrong.
#[test]
fn libraries_are_what_cargo_marks_not_where_they_sit() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/libmark/ws");
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let target = tmp.join("fixture-libmark");
    let _ = std::fs::remove_dir_all(target.join("psync"));
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-psync"))
        .args(["psync", "check"])
        .current_dir(&fixture)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_HOME", tmp.join("cargo-home-libmark"))
        .env("CARGO_TERM_COLOR", "never")
        .output()
        .expect("run cargo psync");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let dir = target.join("psync/summaries");
    let files: Vec<String> = std::fs::read_dir(&dir)
        .expect("summaries")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    let summarized = |krate: &str| {
        files
            .iter()
            .any(|f| f.starts_with(&format!("{krate}-")) && f.ends_with(".json"))
    };
    let library = |krate: &str| {
        files
            .iter()
            .any(|f| f.starts_with(&format!("{krate}-")) && f.ends_with(".library"))
    };
    for krate in ["app", "helper", "itoa"] {
        assert!(summarized(krate), "{krate} was not summarized: {files:?}");
    }
    assert!(library("itoa"), "{files:?}");
    assert!(!library("helper"), "{files:?}");
    assert!(!library("app"), "{files:?}");
}

/// A library's summary leaves out its internal state, `dyn` calls and panics: a certificate whose
/// calls a library's summary decided rests on that, and says so, naming the crate. `labels`
/// calls `itoa`: certified given library opacity, its premise printed. `doubled` stays in the
/// user's code: the compiler's facts alone. Mutant: without the driver's mark at the library
/// boundary, `labels` reads "from the compiler's facts alone".
#[test]
fn library_opacity_is_a_printed_premise() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/opaque");
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let target = tmp.join("fixture-opaque");
    let _ = std::fs::remove_dir_all(target.join("psync"));
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-psync"))
        .args(["psync", "cert"])
        .current_dir(&fixture)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_HOME", tmp.join("cargo-home-opaque"))
        .env("CARGO_TERM_COLOR", "never")
        .output()
        .expect("run cargo psync");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let dir = target.join("psync/cert");
    let table = std::fs::read_to_string(dir.join("table.tsv")).expect("table");
    let row = |function: &str| -> String {
        table
            .lines()
            .find(|l| l.split('\t').nth(1) == Some(function))
            .unwrap_or_else(|| panic!("no row for {function}:\n{table}"))
            .rsplit('\t')
            .next()
            .unwrap()
            .to_string()
    };
    assert_eq!(
        row("labels"),
        "certified: safe, given library opacity (itoa)"
    );
    assert_eq!(
        row("doubled"),
        "certified: safe, from the compiler's facts alone"
    );
    // A function pointer inside a library, as a `dyn` call there: the premise, not unknown.
    assert_eq!(
        row("shared"),
        "certified: safe, given library opacity (bytes)"
    );
    // A library's trait in the user's generic code: resolved over its implementations.
    assert_eq!(
        row("remaining"),
        "certified: safe, given library opacity (bytes)"
    );
    assert!(
        stderr.contains("1 from the compiler's facts alone, 0 resting on declarations or shipped premises, 3 given library opacity"),
        "{stderr}"
    );
    let lean = std::fs::read_to_string(dir.join("Certs.lean")).expect("certificates");
    assert!(lean.contains("library-opaque(itoa)"), "{lean}");
    assert!(lean.contains("library-opaque(bytes)"), "{lean}");
}

/// A `dyn` call is resolved over its implementations in the build; one that calls through a
/// function pointer leaves the call unknown. Before, the link step kept the implementation's
/// effects (a read of `count.txt`) and dropped its opacity, so `totals`, whose two reads the
/// macro overlaps, was certified from the compiler's facts alone, although the pointer may write
/// what the second reads.
#[test]
fn a_dyn_call_through_an_opaque_implementation_is_unknown() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/dynptr");
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fixture-dynptr");
    let _ = std::fs::remove_dir_all(target.join("psync"));
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-psync"))
        .args(["psync", "cert"])
        .current_dir(&fixture)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_TERM_COLOR", "never")
        .output()
        .expect("run cargo psync");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let facts = std::fs::read_to_string(target.join("psync/facts.tsv")).expect("facts");
    let fetch: Vec<&str> = facts
        .lines()
        .find(|l| l.split('\t').nth(1) == Some("fetch_count"))
        .unwrap_or_else(|| panic!("no fact for `fetch_count`:\n{facts}"))
        .split('\t')
        .collect();
    // `site name panics opaque effects`: opaque.
    assert_eq!(fetch[3], "1", "{facts}");
    let table = std::fs::read_to_string(target.join("psync/cert/table.tsv")).expect("table");
    let row = table
        .lines()
        .find(|l| l.split('\t').nth(1) == Some("totals"))
        .unwrap_or_else(|| panic!("no row for `totals`:\n{table}"));
    assert!(row.contains("not certified: guessed"), "{row}");
}

/// A `dyn` call runs the body of whichever implementation it reaches, and an implementation that
/// does not override a provided method runs the trait's default. In the `dyndefault` fixture `Mem`
/// overrides `Store::count` with a body that touches nothing and `Disk` keeps the default, which
/// writes `total.txt`: the call's fact has that write, and `totals` (which reads `total.txt` beside
/// it) is unsafe as the names schedule it. Without the default body, it was certified "from the
/// compiler's facts alone".
#[test]
fn a_dyn_call_reaches_the_default_body() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/dyndefault");
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fixture-dyndefault");
    let _ = std::fs::remove_dir_all(target.join("psync"));
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-psync"))
        .args(["psync", "cert"])
        .current_dir(&fixture)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_TERM_COLOR", "never")
        .output()
        .expect("run cargo psync");
    // An unsafe region fails `cert`.
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    let facts = std::fs::read_to_string(target.join("psync/facts.tsv")).expect("facts");
    let fetch: Vec<&str> = facts
        .lines()
        .find(|l| l.split('\t').nth(1) == Some("fetch_count"))
        .unwrap_or_else(|| panic!("no fact for `fetch_count`:\n{facts}"))
        .split('\t')
        .collect();
    // `site name panics opaque effects`: the default's write, seen through (not opaque).
    assert_eq!(fetch[3], "0", "{facts}");
    assert!(fetch[4].contains("fs\x1fw\x1ftotal.txt"), "{facts}");
    let table = std::fs::read_to_string(target.join("psync/cert/table.tsv")).expect("table");
    let row = table
        .lines()
        .find(|l| l.split('\t').nth(1) == Some("totals"))
        .unwrap_or_else(|| panic!("no row for `totals`:\n{table}"));
    assert!(row.contains("unsafe"), "{row}");
}

/// A macro given literals has the compiler's fact for its invocation: `note!` writes `log.txt`,
/// `oops!` (an error value, as datafusion's `internal_err!`) is seen through, `fail!` returns
/// (opaque), and `inner!`, defined in the function, has none. Mutant: without the facts, each of
/// them is an unknown write in the facts plan.
#[test]
fn a_macros_expansion_has_a_fact() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/macrofact");
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fixture-macrofact");
    let _ = std::fs::remove_dir_all(target.join("psync"));
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-psync"))
        .args(["psync", "cert"])
        .current_dir(&fixture)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_TERM_COLOR", "never")
        .output()
        .expect("run cargo psync");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let facts = std::fs::read_to_string(target.join("psync/facts.tsv"))
        .unwrap_or_else(|e| panic!("facts: {e}\n{stderr}"));
    let row = |name: &str| -> Option<Vec<String>> {
        facts
            .lines()
            .find(|l| l.split('\t').nth(1) == Some(name))
            .map(|l| l.split('\t').map(str::to_string).collect())
    };
    // `site name panics opaque effects`.
    let note = row("note!").unwrap_or_else(|| panic!("no fact for `note!`:\n{facts}"));
    assert_eq!(note[3], "0", "{facts}");
    assert!(note[4].contains("fs\x1fw\x1flog.txt"), "{facts}");
    let oops = row("oops!").unwrap_or_else(|| panic!("no fact for `oops!`:\n{facts}"));
    assert_eq!(oops[3], "0", "{facts}");
    assert!(!oops[4].contains("\x1fw\x1f"), "{facts}");
    let fail = row("fail!").unwrap_or_else(|| panic!("no fact for `fail!`:\n{facts}"));
    assert_eq!(fail[3], "1", "{facts}");
    assert!(row("inner!").is_none(), "{facts}");
    // A static changed without a call of the user's: a write of it (or of any state) in the
    // fact, or an opaque fact. `bump!` is both (`COUNTER += 1` writes through a pointer).
    for (name, state) in [
        ("bump!", "state:app::COUNTER"),
        ("tick!", "state:"),
        ("hit!", "state:"),
    ] {
        let r = row(name).unwrap_or_else(|| panic!("no fact for `{name}`:\n{facts}"));
        assert!(
            r[3] == "1" || r[4].contains(&format!("{state}\x1fw\x1f")),
            "`{name}` neither writes {state} nor is opaque:\n{facts}"
        );
    }
    // An expansion that may panic is an exit, as a call that may panic is.
    for name in ["boom!", "must!"] {
        let r = row(name).unwrap_or_else(|| panic!("no fact for `{name}`:\n{facts}"));
        assert!(r[2] == "1" || r[3] == "1", "`{name}` may panic:\n{facts}");
    }
}

/// P5 for loops, the mutant: `plan_kept` with a statement of the rest run inside the prefix. Its
/// compiled code does not run its plan, and `cargo psync check` fails on it.
#[test]
fn a_loop_whose_code_is_not_its_plan_is_not_validated() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/loops-p5");
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fixture-loops-p5");
    let _ = std::fs::remove_dir_all(target.join("psync"));
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-psync"))
        .args(["psync", "check"])
        .current_dir(&fixture)
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .expect("run cargo psync");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(
        stderr.contains(
            "prefetched loop: each item's prefix runs statements [0, 1] but the plan's prefix is 0..1"
        ),
        "{stderr}"
    );
}

/// What runs after a send or a spawn must not move before what came first (the `downstream`
/// fixture, its database an HTTP server). A read followed by a send to a receiver psync does not
/// follow, or by a spawn of a future it cannot see into, stays in order: that code may write the
/// database. A spawn of an async block whose body is seen adds that body's effects and nothing
/// more: one that writes the database stays in order, one that only counts overlaps the read.
/// Mutant: sends and spawns only write their in-process channel or task, and `relayed` and
/// `spawned_unseen` overlap.
#[test]
fn what_runs_after_a_send_or_spawn_stays_after() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/downstream");
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fixture-downstream");
    let _ = std::fs::remove_dir_all(target.join("psync"));
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-psync"))
        .args(["psync", "check", "--facts"])
        .current_dir(&fixture)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_TERM_COLOR", "never")
        .output()
        .expect("run cargo psync check --facts");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let crates: Vec<CrateFindings> = psync_check::read_all(&target.join("psync").join("findings"));
    let app = crates
        .iter()
        .find(|c| c.crate_name == "app")
        .unwrap_or_else(|| panic!("app was not checked: {stderr}"));
    for sequential in [
        "relayed",
        "spawned_writer",
        "spawned_unseen",
        "relayed_file",
        "relayed_state",
    ] {
        assert!(
            !app.functions.contains_key(sequential),
            "{sequential}: {:?}",
            app.functions
        );
    }
    assert_eq!(
        app.functions.get("spawned_quiet"),
        Some(&(1, 0)),
        "{:?}",
        app.functions
    );
}

/// The facts name the arguments a callee writes through (the sixth column): none for `peek`, which
/// only reads its `&mut Tally`; the first for `bump`, which writes it; the second for `pair`,
/// which writes a `Cell` behind a shared reference. Mutant: marking every argument written (the
/// token rule) gives `"0"` for `peek`.
#[test]
fn the_facts_name_the_arguments_a_callee_writes() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mutargs");
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fixture-mutargs");
    let _ = std::fs::remove_dir_all(target.join("psync"));
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-psync"))
        .args(["psync", "cert"])
        .current_dir(&fixture)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_TERM_COLOR", "never")
        .output()
        .expect("run cargo psync");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let facts = std::fs::read_to_string(target.join("psync/facts.tsv"))
        .unwrap_or_else(|e| panic!("facts: {e}\n{stderr}"));
    let writes = |name: &str| {
        let row: Vec<&str> = facts
            .lines()
            .find(|l| l.split('\t').nth(1) == Some(name))
            .unwrap_or_else(|| panic!("no fact for `{name}`:\n{facts}"))
            .split('\t')
            .collect();
        row.get(5).map(|w| w.to_string())
    };
    assert_eq!(writes("peek").as_deref(), Some(""), "{facts}");
    assert_eq!(writes("bump").as_deref(), Some("0"), "{facts}");
    assert_eq!(writes("pair").as_deref(), Some("1"), "{facts}");
}

/// `book/src/safety/check.md`'s walkthrough and its exercises 1-3: the chapter quotes these
/// findings, edits and schedules. Each step clears `target/psync`, as the exercises say.
#[test]
fn check_chapter_exercises() {
    let book = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../book/src/safety/check.md"),
    )
    .expect("book/src/safety/check.md");
    let (work, run) = fixture_copy_of("walkthrough", "fixture-walkthrough");
    let lib = work.join("app/src/lib.rs");
    let edit = |from: &str, to: &str| {
        let text = std::fs::read_to_string(&lib).expect("source");
        assert_eq!(text.matches(from).count(), 1, "{from}");
        std::fs::write(&lib, text.replace(from, to)).expect("source");
    };
    let psync = |command: &str| {
        let _ = std::fs::remove_dir_all(work.join("target/psync"));
        let (ok, stderr) = run(&[command]);
        assert!(ok, "{stderr}");
        stderr
    };
    let kinds = || -> Vec<String> {
        let crates: Vec<CrateFindings> = psync_check::read_all(&work.join("target/psync/findings"));
        let app = crates.iter().find(|c| c.crate_name == "app").expect("app");
        let mut kinds: Vec<String> = app
            .findings
            .iter()
            .filter(|f| f.severity == Severity::Warning)
            .map(|f| f.kind.clone())
            .collect();
        kinds.sort();
        kinds
    };
    let quoted = |output: &str, lines: &[&str]| {
        for line in lines {
            assert!(output.contains(line), "{line}\n{output}");
            assert!(book.contains(line.trim()), "book: {line}");
        }
    };
    // The walkthrough itself: `motd.txt` may name `cache.json`, so both reads conflict.
    let original = std::fs::read_to_string(&lib).expect("source");
    let base = psync("check");
    assert!(base.contains("2 warning(s), 0 note(s)"), "{base}");
    assert_eq!(kinds(), ["conflict", "conflict"]);
    quoted(&base, &["the paths differ, but may"]);
    let built = psync("build");
    quoted(
        &built,
        &[
            "n0 -> n2 (write file `\"cache.json\"` (refresh, per the compiler) vs read file `\"motd.txt\"` (motd, per the compiler))",
            "level 0: n0\n",
            "level 1: n1 || n2",
        ],
    );
    assert!(built.contains(": 0 warning(s)"), "{built}");
    psync("fix");
    let fixed = std::fs::read_to_string(&lib).expect("source");
    assert!(fixed.contains("#[psync::seq]\n    let cache"), "{fixed}");
    assert!(fixed.contains("#[psync::seq]\n    let banner"), "{fixed}");
    std::fs::write(&lib, &original).expect("source");
    // 1: `motd` reads the cache too.
    edit(
        "async fn motd() -> io::Result<String> { std::fs::read_to_string(\"motd.txt\") }",
        "async fn motd() -> io::Result<String> { std::fs::read_to_string(\"cache.json\") }",
    );
    let one = psync("check");
    assert!(one.contains("2 warning(s)"), "{one}");
    assert_eq!(kinds(), ["conflict", "conflict"]);
    let built = psync("build");
    quoted(
        &built,
        &[
            "n0 -> n1 (write file `\"cache.json\"` (refresh, per the compiler) vs read file `\"cache.json\"` (load, per the compiler))",
            "n0 -> n2 (write file `\"cache.json\"` (refresh, per the compiler) vs read file `\"cache.json\"` (motd, per the compiler))",
            "level 0: n0\n",
            "level 1: n1 || n2",
        ],
    );
    assert!(built.contains(": 0 warning(s)"), "{built}");
    // 2: back to `motd.txt`, and a helper that may panic first.
    edit(
        "read_to_string(\"cache.json\") }\n\n#",
        "read_to_string(\"motd.txt\") }\n\n#",
    );
    edit(
        "#[graph(calls = read, explain)]",
        "async fn banner_or_panic() -> String { std::fs::read_to_string(\"motd.txt\").unwrap() }\n\n\
         #[graph(calls = read, explain)]",
    );
    edit(
        "    refresh().await?;\n    let cache = load().await?;\n    let banner = motd().await?;",
        "    let banner = banner_or_panic().await;\n    refresh().await?;\n    let cache = load().await?;",
    );
    let two = psync("check");
    assert!(two.contains("3 warning(s)"), "{two}");
    assert_eq!(kinds(), ["conflict", "conflict", "speculative-write"]);
    assert!(
        two.contains("`write file \"cache.json\"` (via refresh -> std::fs::write)"),
        "{two}"
    );
    // 3: `fix` orders all three; `build`, on the unfixed code, reaches the same schedule.
    let rebuilt = psync("build");
    quoted(
        &rebuilt,
        &[
            "n0: banner = banner_or_panic() [await] {read file `\"motd.txt\"` (banner_or_panic, per the compiler)}",
            "n0 -> n1 (write file `\"cache.json\"` (refresh, per the compiler) vs read file `\"motd.txt\"` (banner_or_panic, per the compiler))",
            "level 0: n0->n1->n2",
        ],
    );
    let fixed = psync("fix");
    assert!(
        fixed.contains("inserted 2 `#[psync::seq]` hint(s)"),
        "{fixed}"
    );
    let source = std::fs::read_to_string(&lib).expect("source");
    assert!(source.contains("#[psync::seq]\n    refresh()"), "{source}");
    assert!(source.contains("#[psync::seq]\n    let cache"), "{source}");
}

/// `book/src/safety/facts.md` exercises 1 and 2: the plain schedule, then the one facts give.
#[test]
fn facts_chapter_exercises() {
    let book = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../book/src/safety/facts.md"),
    )
    .expect("book/src/safety/facts.md");
    let (work, run) = fixture_copy_of("facts", "fixture-facts");
    let lib = work.join("app/src/lib.rs");
    let build = |lines: &[&str], summary: &str| {
        let _ = std::fs::remove_dir_all(work.join("target"));
        let (ok, stderr) = run(&["build"]);
        assert!(ok, "{stderr}");
        // The first explain is the plain build's, the last the one with facts.
        let (plain, facts) = stderr.split_once("with compiler facts").expect(&stderr);
        assert!(facts.contains(summary), "{stderr}");
        for line in lines {
            let (when, output) = line.split_at(1);
            let output = output.trim_start();
            assert!(
                if when == "p" { plain } else { facts }.contains(output),
                "{output}\n{stderr}"
            );
            assert!(book.contains(output), "book: {output}");
        }
    };
    // 1: `create` sounds like a write; the bodies only read.
    build(
        &[
            "p n0 -> n1 (write `db` \"sales\" (create_view) vs read `db` \"sales\" (get_totals))",
            "f {read file (create_view, per the compiler)}",
            "f n0 || n1",
        ],
        "1 concurrent level(s)",
    );
    // 2: `create_view` writes a computed path, which may be the one `get_totals` reads.
    let text = std::fs::read_to_string(&lib).expect("source");
    let read = "std::fs::read_to_string(format!(\"{name}.sql\"))";
    assert_eq!(text.matches(read).count(), 1);
    let write = "std::fs::write(format!(\"{name}.sql\"), b\"\")?;\n        Ok(String::new())";
    std::fs::write(&lib, text.replace(read, write)).expect("source");
    build(
        &[
            "f n0 -> n1 (write file (create_view, per the compiler) vs read file (get_totals, per the compiler))",
        ],
        "0 concurrent level(s)",
    );
}
