//! Black-box contracts for the proof gates; also runnable with `rustc --test`.
use std::{
    fs,
    os::unix::fs::PermissionsExt,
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

/// Build and logging must succeed independently of the axiom text lake prints.
#[test]
fn lean_wrapper_contract() {
    for (build_code, report, log_fails, targets, expected) in [
        (0, "propext", false, vec![], 0),
        (0, "propext", false, vec!["CustomTarget"], 0),
        (23, "propext", false, vec![], 23),
        (0, "propext", true, vec![], 1),
        (0, "Extra.assumption", false, vec![], 1),
    ] {
        let f = Fixture::new();
        for dir in ["scripts", "verify", ".elan/toolchains/fake---v1/bin"] {
            fs::create_dir_all(f.0.join(dir)).unwrap();
        }
        // Exercise the pinned-toolchain path without inheriting the host's LEAN_BIN.
        f.write("verify/lean-toolchain", "fake:v1\n");
        let root = option_env!("CARGO_MANIFEST_DIR").unwrap_or(".");
        for script in ["lean-gate.sh", "check-axioms.sh"] {
            let dest = f.0.join("scripts").join(script);
            fs::copy(PathBuf::from(root).join("scripts").join(script), &dest).unwrap();
            fs::set_permissions(dest, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let lake = f.write(
            ".elan/toolchains/fake---v1/bin/lake",
            &format!(
                "#!/usr/bin/env bash\nprintf '%s\\n' \"$PWD\" \"$@\" > invocation\necho \"'fixture' depends on axioms: [{report}]\"\necho fake-stderr >&2\nexit {build_code}\n"
            ),
        );
        fs::set_permissions(lake, fs::Permissions::from_mode(0o755)).unwrap();
        let log = f.0.join("build.log");
        if log_fails {
            // An existing directory is unwritable as a file even when tests run as root.
            fs::create_dir(&log).unwrap();
        }
        let output = Command::new("bash")
            .arg(f.0.join("scripts/lean-gate.sh"))
            .arg(&log)
            .args(&targets)
            .env("HOME", &f.0)
            .env_remove("LEAN_BIN")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(expected),
            "build={build_code}, log_fails={log_fails}: {stdout}{stderr}"
        );
        let wanted = if targets.is_empty() {
            vec!["PsyncVerify", "GeneratedCerts"]
        } else {
            targets
        };
        assert_eq!(
            fs::read_to_string(f.0.join("verify/invocation")).unwrap(),
            format!("{}/verify\nbuild\n{}\n", f.0.display(), wanted.join("\n"))
        );
        if !log_fails {
            let saved = fs::read_to_string(log).unwrap();
            assert!(saved.contains(report));
            assert!(saved.contains("fake-stderr"));
        }
        if build_code != 0 || log_fails {
            assert!(
                !stdout.contains("check-axioms:"),
                "checker ran after failed pipeline"
            );
        } else if expected == 0 {
            assert!(stdout.contains("check-axioms: OK"));
        } else {
            assert!(stdout.contains("check-axioms: FAIL"));
        }
    }
}
