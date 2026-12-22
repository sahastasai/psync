//! Black-box contracts for the proof gates; also runnable with `rustc --test`.
use std::{
    fs::{self, File},
    io,
    os::unix::{
        fs::PermissionsExt,
        process::{CommandExt, ExitStatusExt},
    },
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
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
    /// File capture cannot block on inherited pipes. Each command gets its own process group.
    fn output(&self, command: &mut Command, limit: Duration) -> io::Result<Output> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let stdout = self.0.join(format!("stdout-{id}"));
        let stderr = self.0.join(format!("stderr-{id}"));
        let mut child = command
            .process_group(0)
            .stdout(File::create(&stdout)?)
            .stderr(File::create(&stderr)?)
            .spawn()?;
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(Some(status)),
                Ok(None) => (),
                Err(error) => break Err(error),
            }
            if started.elapsed() >= limit {
                break Ok(None);
            }
            thread::sleep(Duration::from_millis(10));
        };
        // Also clean up background descendants of a producer that already exited.
        let killed = Command::new("kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if !matches!(status, Ok(Some(_))) {
            // Reap even if group signalling failed; never leave the direct child running.
            child.kill()?;
            child.wait()?;
            status?;
            if !killed?.success() {
                return Err(io::Error::other("could not kill fixture process group"));
            }
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "fixture deadline exceeded",
            ));
        }
        killed?;
        Ok(Output {
            status: status?.unwrap(),
            stdout: fs::read(stdout)?,
            stderr: fs::read(stderr)?,
        })
    }
    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, text).unwrap();
        path
    }
    fn check(&self, script: &str, files: &[PathBuf], code: i32) {
        let root = option_env!("CARGO_MANIFEST_DIR").unwrap_or(".");
        let mut command = Command::new("bash");
        command
            .arg(PathBuf::from(root).join("scripts").join(script))
            .args(files);
        let output = self.output(&mut command, Duration::from_secs(5)).unwrap();
        assert_eq!(
            output.status.code(),
            Some(code),
            "{script}: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
/// Where `lean-gate.sh` looks for `lake` when `$LEAN_BIN` is unset, given `fake:v1`.
const PINNED: &str = ".elan/toolchains/fake---v1/bin";

impl Fixture {
    /// A copy of the gate scripts pinned to toolchain `fake:v1`, with `$HOME` at the fixture.
    fn gate() -> Self {
        let f = Self::new();
        for dir in ["scripts", "verify"] {
            fs::create_dir(f.0.join(dir)).unwrap();
        }
        f.write("verify/lean-toolchain", "fake:v1\n");
        let root = option_env!("CARGO_MANIFEST_DIR").unwrap_or(".");
        for script in ["lean-gate.sh", "check-axioms.sh"] {
            let dest = f.0.join("scripts").join(script);
            fs::copy(PathBuf::from(root).join("scripts").join(script), &dest).unwrap();
            fs::set_permissions(dest, fs::Permissions::from_mode(0o755)).unwrap();
        }
        f
    }
    /// An executable fake `lake` in `dir` that records its call, prints `report`, exits `code`.
    fn lake(&self, dir: &str, report: &str, code: i32) {
        self.lake_script(
            dir,
            &format!("echo \"'fixture' depends on axioms: [{report}]\"\necho fake-stderr >&2\nexit {code}\n"),
        );
    }
    fn lake_script(&self, dir: &str, body: &str) {
        fs::create_dir_all(self.0.join(dir)).unwrap();
        let lake = self.write(
            &format!("{dir}/lake"),
            &format!("#!/usr/bin/env bash\nprintf '%s\\n' \"$PWD\" \"$@\" > invocation\n{body}"),
        );
        fs::set_permissions(lake, fs::Permissions::from_mode(0o755)).unwrap();
    }
    /// Runs the copied gate; `lean_bin` is relative to the fixture, and the host's is never inherited.
    fn run_gate(&self, log: &PathBuf, targets: &[&str], lean_bin: Option<&str>) -> Output {
        let mut cmd = Command::new("bash");
        cmd.arg(self.0.join("scripts/lean-gate.sh"))
            .arg(log)
            .args(targets)
            .env("HOME", &self.0)
            .env_remove("LEAN_BIN");
        if let Some(dir) = lean_bin {
            cmd.env("LEAN_BIN", self.0.join(dir));
        }
        self.output(&mut cmd, Duration::from_secs(5)).unwrap()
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
        // Lake 4.22's real output when one root fails after another printed its report.
        (
            "info: Good.lean:2:0: 'good' does not depend on any axioms\n\
             \u{2716} [4/5] Building Bad\nerror: Bad.lean:1:23: type mismatch\n\
             Some required builds logged failures:\n- Bad\nerror: build failed\n",
            1,
        ),
        (
            "'safe' does not depend on any axioms\nerror: build failed\n",
            1,
        ),
        (
            "'safe' does not depend on any axioms\n\u{2716} [4/5] Building Bad\n",
            1,
        ),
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
        let f = Fixture::gate();
        f.lake(PINNED, report, build_code);
        let log = f.0.join("build.log");
        if log_fails {
            // An existing directory is unwritable as a file even when tests run as root.
            fs::create_dir(&log).unwrap();
        }
        let output = f.run_gate(&log, &targets, None);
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

/// `$LEAN_BIN` replaces the pinned toolchain outright; a missing `lake` refuses (exit 2)
/// before anything runs or any log is written.
#[test]
fn lean_wrapper_toolchain_selection() {
    // The pinned fake fails the build (99), so falling back to it can never pass.
    // (pinned lake present, LEAN_BIN as (dir, has lake), expected exit)
    for (pinned, lean_bin, expected) in [
        (true, None, 99),
        (true, Some(("alt/bin", true)), 0),
        (false, Some(("alt/bin", true)), 0),
        (true, Some(("alt/bin", false)), 2),
        (false, None, 2),
    ] {
        let f = Fixture::gate();
        if pinned {
            f.lake(PINNED, "propext", 99);
        }
        if let Some((dir, true)) = lean_bin {
            f.lake(dir, "propext", 0);
        }
        let log = f.0.join("build.log");
        let output = f.run_gate(&log, &[], lean_bin.map(|(dir, _)| dir));
        let stdout = String::from_utf8_lossy(&output.stdout);
        let case = format!("pinned={pinned}, LEAN_BIN={lean_bin:?}");
        assert_eq!(output.status.code(), Some(expected), "{case}: {stdout}");
        let refused = expected == 2;
        assert_eq!(f.0.join("verify/invocation").exists(), !refused, "{case}");
        assert_eq!(log.exists(), !refused, "{case}: log written iff lake ran");
        assert_eq!(
            stdout.contains("lean-gate: FAIL, no lake for fake:v1"),
            refused,
            "{case}: {stdout}"
        );
    }
}

/// A valid report cannot turn an interrupted build into a successful gate.
#[test]
fn lean_wrapper_interruption() {
    let f = Fixture::gate();
    let report = "'interrupted' depends on axioms: [propext]\n";
    f.lake_script(
        PINNED,
        "echo \"'interrupted' depends on axioms: [propext]\"\nkill -s TERM \"$$\"\n",
    );
    // Establish that the producer really dies from SIGTERM, rather than merely exiting 143.
    let producer = f
        .output(
            Command::new(f.0.join(PINNED).join("lake")).current_dir(f.0.join("verify")),
            Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(producer.status.signal(), Some(15));
    assert_eq!(producer.stdout, report.as_bytes());

    let log = f.0.join("build.log");
    let output = f.run_gate(&log, &[], None);
    assert_eq!(output.status.code(), Some(143), "{output:?}");
    assert!(fs::read_to_string(log).unwrap().contains(report));
    assert!(!String::from_utf8_lossy(&output.stdout).contains("check-axioms:"));
}

/// Reusing a log path must replace, rather than append to or reuse, old evidence.
#[test]
fn lean_wrapper_stale_log() {
    for (body, expected, saved) in [
        ("exit 0\n", 1, ""),
        ("echo fresh-failure >&2\nexit 23\n", 23, "fresh-failure\n"),
    ] {
        let f = Fixture::gate();
        let log = f.0.join("build.log");
        f.lake(PINNED, "propext", 0);
        let previous = f.run_gate(&log, &[], None);
        assert_eq!(previous.status.code(), Some(0), "{previous:?}");
        assert!(
            fs::read_to_string(&log)
                .unwrap()
                .contains("depends on axioms")
        );

        f.lake_script(PINNED, body);
        let output = f.run_gate(&log, &[], None);
        assert_eq!(output.status.code(), Some(expected), "{body}: {output:?}");
        assert_eq!(fs::read_to_string(&log).unwrap(), saved, "{body}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(stdout.contains("check-axioms: FAIL"), expected == 1);
        assert!(!stdout.contains("check-axioms: OK"));
        if expected == 23 {
            assert!(!stdout.contains("check-axioms:"));
        }
    }
}

/// A producer can print valid evidence and then hang, including inside the wrapper pipeline.
#[test]
fn lean_wrapper_deadline() {
    let f = Fixture::gate();
    f.lake_script(PINNED, "echo \"'hanging' depends on axioms: [propext]\"\necho $$ > producer-pid\nwhile :; do :; done\n");
    let mut command = Command::new("bash");
    command
        .arg(f.0.join("scripts/lean-gate.sh"))
        .arg(f.0.join("build.log"))
        .env("HOME", &f.0)
        .env_remove("LEAN_BIN");
    let started = Instant::now();
    let result = f.output(&mut command, Duration::from_millis(300));
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
    assert!(started.elapsed() < Duration::from_secs(3));
    let pid = fs::read_to_string(f.0.join("verify/producer-pid")).unwrap();
    // SIGKILL lands asynchronously on a task running on another CPU, and a killed
    // descendant may remain a zombie until reaped: poll for dead (Z or gone), bounded.
    let state = || {
        fs::read_to_string(format!("/proc/{}/stat", pid.trim()))
            .ok()
            .map(|stat| stat.split(") ").nth(1).unwrap().chars().next())
    };
    let deadline = Instant::now() + Duration::from_secs(2);
    while matches!(state(), Some(s) if s != Some('Z')) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    if let Some(state) = state() {
        if state != Some('Z') {
            // Keep a failed cleanup control from leaking its deliberate busy loop.
            let _ = Command::new("kill").args(["-KILL", pid.trim()]).status();
        }
        assert_eq!(state, Some('Z'), "producer survived process-group cleanup");
    }
    assert!(
        fs::read_to_string(f.0.join("build.log"))
            .unwrap()
            .contains("propext")
    );
}

/// Parent exit must not leave a descendant running or wait on its inherited output.
#[test]
fn fixture_exited_parent() {
    let f = Fixture::new();
    let mut command = Command::new("bash");
    command.arg("-c").arg(
        "sleep 30 & echo $! > descendant-pid; echo parent-output; echo parent-error >&2; exit 0",
    ).current_dir(&f.0);
    let started = Instant::now();
    let output = f.output(&mut command, Duration::from_secs(1)).unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"parent-output\n");
    assert_eq!(output.stderr, b"parent-error\n");
    assert!(started.elapsed() < Duration::from_secs(3));
    let pid = fs::read_to_string(f.0.join("descendant-pid")).unwrap();
    // Allow the group signal to be delivered before observing the descendant.
    let stopped = (0..100).any(|_| {
        let stat = fs::read_to_string(format!("/proc/{}/stat", pid.trim()));
        if stat.is_err() || stat.unwrap().split(") ").nth(1).unwrap().starts_with('Z') {
            true
        } else {
            thread::sleep(Duration::from_millis(10));
            false
        }
    });
    if !stopped {
        let _ = Command::new("kill").args(["-KILL", pid.trim()]).status();
    }
    assert!(stopped, "descendant survived exited-parent cleanup");
}

/// Exercise the real mutation gate; fake elaboration output is not proof evidence.
#[test]
fn loop_source_mutation_gate_contract() {
    let root = PathBuf::from(option_env!("CARGO_MANIFEST_DIR").unwrap_or("."));
    let f = Fixture::new();
    fs::create_dir_all(f.0.join("verify/gates")).unwrap();
    for name in [
        "lean-toolchain",
        "Loops.lean",
        "CharonReplayEq.lean",
        "gates/loop-srcmut.sh",
    ] {
        fs::copy(
            root.join("verify").join(name),
            f.0.join("verify").join(name),
        )
        .unwrap();
    }
    f.lake_script(
        "fake-bin",
        r#"
case "$1" in
  build) [ "$MODE" != build_fail ]; exit $? ;;
esac
src=$3
case "$src" in
  Loops.lean)
    [ "$MODE" != control_fail ] || exit 1
    if [ "$MODE" = wrong_axioms ]; then
      echo "'Psync.prefetch_correct' depends on axioms: [sorryAx]"
    else
      echo "'Psync.prefetch_correct' depends on axioms: [propext, Classical.choice, Quot.sound]"
    fi
    exit 0 ;;
  CharonReplayEq.lean)
    [ "$MODE" != missing_report ] || exit 0
    echo "'PsyncCharon.Replay.mutant_breaks_fold' does not depend on any axioms"
    exit 0 ;;
esac
case "$src" in
  */NoIndependence.lean) theorem=prefetch_correct; pass_mode=independence_pass ;;
  */NoAlias.lean) theorem=mutant_breaks_fold; pass_mode=alias_pass ;;
  *) exit 2 ;;
esac
[ "$MODE" != "$pass_mode" ] || exit 0
line=$(awk -v name="$theorem" '$1=="theorem" && $2==name {print NR+1}' "$src")
case "$MODE" in
  unrelated_error) line=1 ;;
  silent_failure) exit 1 ;;
  wrong_file) src=Unrelated.lean ;;
esac
echo "$src:$line:0: error: fixture rejection"
exit 1
"#,
    );
    for (mode, success) in [
        ("ok", true),
        ("build_fail", false),
        ("control_fail", false),
        ("wrong_axioms", false),
        ("missing_report", false),
        ("independence_pass", false),
        ("alias_pass", false),
        ("unrelated_error", false),
        ("silent_failure", false),
        ("wrong_file", false),
    ] {
        let logs = f.0.join(mode);
        let mut command = Command::new("bash");
        command
            .arg(f.0.join("verify/gates/loop-srcmut.sh"))
            .env("LEAN_BIN", f.0.join("fake-bin"))
            .env("LAKE", f.0.join("fake-bin/lake"))
            .env("LOOP_MUT_LOG_DIR", &logs)
            .env("MODE", mode);
        let output = f.output(&mut command, Duration::from_secs(5)).unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            output.status.success(),
            success,
            "{mode}: {stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(stdout.contains("LOOP_SRCMUT_PASS"), success, "{mode}");
        if success {
            for file in [
                "build.log",
                "Loops-control.log",
                "CharonReplayEq-control.log",
                "NoIndependence.log",
                "NoAlias.log",
            ] {
                assert!(logs.join(file).is_file(), "missing {file}");
            }
        }
    }
}
