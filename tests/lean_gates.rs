//! Black-box contracts for the proof gates; also runnable with `rustc --test`.
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "psync-gates-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, text).unwrap();
        path
    }
    fn check(&self, script: &str, files: &[PathBuf], code: i32) {
        let root = option_env!("CARGO_MANIFEST_DIR").unwrap_or(".");
        let output = Command::new("bash")
            .arg(PathBuf::from(root).join("scripts").join(script))
            .args(files)
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(code),
            "{script}: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn axiom_gate_contract() {
    let f = Fixture::new();
    for (text, code) in [
        ("'safe' does not depend on any axioms\n", 0),
        (
            "'safe' depends on axioms: [propext, Classical.choice, Quot.sound]\n",
            0,
        ),
        (
            "'unsafe' depends on axioms: [propext, Extra.assumption]\n",
            1,
        ),
        ("'unsafe' depends on axioms: [sorryAx]\n", 1),
        (
            "warning: declaration uses 'sorry'\n'safe' does not depend on any axioms\n",
            1,
        ),
        ("", 1),
        ("Build completed successfully\n", 1),
        (
            "'unsafe' depends on axioms: [propext,\n Extra.assumption]\n",
            1,
        ),
        (
            "'unsafe' depends on axioms: [propext, Extra.assumption\n",
            1,
        ),
    ] {
        let log = f.write("build.log", text);
        f.check("check-axioms.sh", &[log], code);
    }
    f.check("check-axioms.sh", &[f.0.join("missing.log")], 1);
}

#[test]
fn docs_gate_contract() {
    let f = Fixture::new();
    let lake = f.write(
        "lakefile.lean",
        "lean_lib Example where\n  roots := #[`Alpha, `Beta]\n",
    );
    for (text, code) in [
        ("`Alpha.lean` and `Beta.lean`\n", 0),
        ("`Alpha.lean`\n", 1),
        ("`NotAlpha.lean` and `Beta.lean`\n", 1),
        ("`AlphaXlean` and `Beta.lean`\n", 1),
    ] {
        let readme = f.write("README.md", text);
        f.check("check-verify-docs.sh", &[lake.clone(), readme], code);
    }
    let empty = f.write("empty.lean", "-- no roots\n");
    f.check("check-verify-docs.sh", &[empty, f.0.join("README.md")], 2);
}
