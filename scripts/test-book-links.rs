//! Offline controls for the rendered-book checker. Run from the repository root:
//! rustc --edition=2021 --test scripts/test-book-links.rs -o /tmp/psync-book-links && /tmp/psync-book-links
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Book(PathBuf);

impl Book {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "psync-links-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn page(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn check(&self, expected: i32, diagnostic: &str) {
        self.check_script("scripts/check-book-links.py", expected, diagnostic);
    }

    fn check_script(&self, script: &str, expected: i32, diagnostic: &str) {
        let output = Command::new("python3")
            .arg(script)
            .arg(&self.0)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            output.status.code(),
            Some(expected),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            stdout.contains(diagnostic),
            "expected {:?} in: {}",
            diagnostic,
            stdout
        );
    }
}

impl Drop for Book {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn valid_relative_links_fragments_images_and_external_urls() {
    let b = Book::new();
    b.page("index.html", r##"<main id="top"><a href="#top">self</a><a href="chapter/page.html#duplicate-1">chapter</a><img src="image.svg"><a href="https://example.invalid">external</a><a href="//example.invalid">external</a></main>"##);
    b.page(
        "chapter/page.html",
        r##"<main id="duplicate-1"><a href="../index.html#top">back</a></main>"##,
    );
    b.page("image.svg", "<svg/>");
    b.check(0, "0 broken link(s)");
}

#[test]
#[should_panic(expected = "expected \"no such page\" in: 1 page(s), 0 broken link(s)")]
fn failure_message_shows_the_expected_diagnostic_and_the_output() {
    let b = Book::new();
    b.page("index.html", "<main></main>");
    b.check(0, "no such page");
}

#[test]
fn missing_file_is_rejected() {
    let b = Book::new();
    b.page(
        "index.html",
        r#"<main><a href="missing.html">missing</a></main>"#,
    );
    b.check(1, "no such page");
}

#[test]
fn wrong_fragment_is_rejected_on_an_existing_page() {
    let b = Book::new();
    b.page(
        "index.html",
        r#"<main><a href="chapter.html#absent">wrong</a></main>"#,
    );
    b.page("chapter.html", r#"<main id="present">chapter</main>"#);
    b.check(1, "no such anchor");
}

#[test]
fn root_and_escaping_links_are_rejected() {
    for (link, message) in [
        ("/chapter.html", "site's root"),
        ("../escape.html", "outside the book"),
    ] {
        let b = Book::new();
        b.page(
            "index.html",
            &format!("<main><a href=\"{link}\">bad</a></main>"),
        );
        b.check(1, message);
    }
}

#[test]
fn api_source_fallback_and_built_api_anchors() {
    let b = Book::new();
    b.page(
        "index.html",
        r#"<main><a href="api/psync/index.html#item">API</a></main>"#,
    );
    b.check(0, "0 broken link(s)");
    b.page("api/psync/index.html", "<main>API without item</main>");
    b.check(1, "no such anchor");
    b.page("api/psync/index.html", r#"<main id="item">API</main>"#);
    b.check(0, "0 broken link(s)");
}

#[test]
fn empty_missing_and_print_only_builds_are_rejected() {
    let b = Book::new();
    b.check(1, "no book pages");
    b.page("print.html", "<main>Only the excluded print page</main>");
    b.check(1, "no book pages");
    fs::remove_dir_all(&b.0).unwrap();
    b.check(1, "no book pages");
}

#[test]
fn html_attributes_are_parsed_without_interpreting_script_or_comment_text() {
    let b = Book::new();
    b.page(
        "index.html",
        r##"<script>document.write(`<link href="./static.files/${f}">`)</script>
<!-- <a href="comment-missing.html"> -->
<p>&lt;a href="example-missing.html"&gt;</p>
<a href='chapter.html#ok'>single quotes</a><img src=image.svg>"##,
    );
    b.page("chapter.html", "<p id='ok'>OK</p>");
    b.page("image.svg", "<svg/>");
    b.check(0, "0 broken link(s)");
    b.page(
        "index.html",
        "<aside><a href='missing.html'>broken sidebar</a></aside>",
    );
    b.check(1, "no such page");
}

#[test]
fn rustdoc_ranges_require_ordered_existing_endpoints_and_source_location() {
    for source in [
        "api/src/crate/lib.rs.html",
        "api/check/src/crate/lib.rs.html",
    ] {
        let b = Book::new();
        b.page(source, "<span id='10'></span><span id='20'></span>");
        for (anchor, code) in [("10-20", 0), ("20-10", 1), ("10-21", 1), ("9-20", 1)] {
            b.page(
                "index.html",
                &format!("<a href='{source}#{anchor}'>source</a>"),
            );
            b.check(
                code,
                if code == 0 {
                    "0 broken link(s)"
                } else {
                    "no such anchor"
                },
            );
        }
    }
    let b = Book::new();
    b.page("index.html", "<a href='chapter.html#10-20'>not Rustdoc</a>");
    b.page("chapter.html", "<span id='10'></span><span id='20'></span>");
    b.check(1, "no such anchor");
}

#[test]
fn missing_lean_generated_targets_still_fail() {
    let b = Book::new();
    b.page(
        "index.html",
        "<a href='api/lean/Init/Tactic.html'>missing Lean page</a>",
    );
    b.page("api/lean/index.html", "<main>Lean</main>");
    b.check(1, "no such page");
}

#[test]
fn top_fragment_resolves_on_any_existing_page_only() {
    let b = Book::new();
    b.page(
        "index.html",
        "<a href='chapter.html#top'>up</a><a href='#TOP'>up</a>",
    );
    b.page("chapter.html", "<p>no ids</p>");
    b.check(0, "0 broken link(s)");
    b.page("index.html", "<a href='missing.html#top'>up</a>");
    b.check(1, "no such page");
    b.page("index.html", "<a href='chapter.html#topic'>near miss</a>");
    b.check(1, "no such anchor");
}

#[test]
fn lean_auxiliary_anchors_are_exempt_but_other_lean_anchors_are_not() {
    let b = Book::new();
    b.page("api/lean/Schedule.html", "<a href='Cert.html#Cert.ok._proof_1'>aux</a><a href='Cert.html#instRepr._@.Cert._hyg.162'>hyg</a>");
    b.page("api/lean/Cert.html", "<span id='Cert.ok'></span>");
    b.check(0, "0 broken link(s)");
    b.page(
        "api/lean/Schedule.html",
        "<a href='Cert.html#Cert.missing'>gone</a>",
    );
    b.check(1, "no such anchor");
    b.page(
        "api/lean/Schedule.html",
        "<a href='Cert.html#Cert.ok._proof_x'>near miss</a>",
    );
    b.check(1, "no such anchor");
}

#[test]
fn third_party_lean_pages_are_skipped_but_ours_and_links_into_them_are_checked() {
    let b = Book::new();
    b.page(
        "api/lean/Init/Core.html",
        "<a href='../Lean/Missing.html'>upstream</a>",
    );
    b.page(
        "api/lean/Schedule.html",
        "<a href='Init/Core.html'>core</a>",
    );
    b.check(0, "1 third-party Lean page(s)");
    b.page(
        "api/lean/Schedule.html",
        "<a href='Init/Missing.html'>core</a>",
    );
    b.check(1, "no such page");
}

#[test]
fn a_known_defect_that_no_longer_occurs_is_reported() {
    let b = Book::new();
    b.page(
        "api/psync/snapshot/trait.Versioned.html",
        "<main>fixed upstream</main>",
    );
    b.check(1, "no longer broken; delete the line");
    b.page(
        "api/psync/snapshot/trait.Versioned.html",
        "<script src='../../trait.impl/psync/snapshot/trait.Versioned.js'></script><a href='../../trait.impl/psync/snapshot/trait.Versioned.js'>js</a>",
    );
    b.check(0, "0 broken link(s)");
}

#[test]
fn malformed_known_defects_fail_even_when_the_source_page_is_absent() {
    let b = Book::new();
    b.page("index.html", "<main>valid book</main>");
    b.page(
        "scripts/check-book-links.py",
        &fs::read_to_string("scripts/check-book-links.py").unwrap(),
    );
    let script = b.0.join("scripts/check-book-links.py");
    let script = script.to_str().unwrap();
    for record in [
        "missing.html",
        "missing.html: ",
        ": missing.js",
        "/missing.html: missing.js",
        "../missing.html: missing.js",
        "chapter/../missing.html: missing.js",
        "missing.txt: missing.js",
    ] {
        b.page(
            "scripts/book-links-known.txt",
            &format!("# fixture\n{record}\n"),
        );
        b.check_script(
            script,
            1,
            "book-links-known.txt:2: invalid known-defect record",
        );
    }
    b.page(
        "scripts/book-links-known.txt",
        "# absent pages are valid in a partial build\nmissing.html: missing.js\n",
    );
    b.check_script(script, 0, "0 broken link(s)");
    b.page("missing.html", "<a href='missing.js'>known defect</a>");
    b.check_script(script, 0, "0 broken link(s)");
    b.page("missing.html", "<a href='other.js'>different defect</a>");
    b.check_script(script, 1, "other.js: no such file");
}
