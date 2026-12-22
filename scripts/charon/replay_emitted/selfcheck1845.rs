//! One-command self-check of the #1833/#1837 archived replay review controls (#1845).
//!
//! `selfcheck1845 FRESH_OUT REPO SAVED_REPLAY_OUTPUT [RUSTUP]` runs the existing controls
//! (format, `-Dwarnings` compiles, replay unit tests, `audit1833` audit/mutants/refusals/
//! prerequisite-mutants, `env1837`) in order. Each stage leaves
//! `FRESH_OUT/NN-name/{command,exit,stdout,stderr,elapsed-ms}`; the first unexpected status
//! stops the run and every earlier receipt stays. Compiles run under `trs` resource bounds;
//! the controls that start their own `trs` jobs run directly.
//!
//! Exit 0: every stage passed. 1: a stage failed (see `RESULT.tsv`). 2: refused before
//! `FRESH_OUT` was created (usage, missing executable, existing output, ancestor Cargo
//! configuration). Diagnostic acceptance only: not a proof, and no Prusti/Lean host claim.
use std::{
    env,
    ffi::OsString,
    fs::{self, File},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    thread::sleep,
    time::{Duration, Instant},
};

const RUSTUP: &str = "/nix/store/90ljbla2hjxx5w372fcwsl82i5pvn771-rustup-1.29.0/bin/rustup";
const TOOLCHAIN: &str = "nightly-2026-08-15";
const SOURCES: [&str; 4] = ["env1837", "audit1833", "replay1833", "selfcheck1845"];
const MINUTE: Duration = Duration::from_secs(60);

struct Stage {
    name: String,
    program: PathBuf,
    args: Vec<OsString>,
    timeout: Duration,
}

fn stage<I: IntoIterator<Item = S>, S: Into<OsString>>(
    name: &str,
    program: impl Into<PathBuf>,
    args: I,
    timeout: Duration,
) -> Stage {
    let args = args.into_iter().map(Into::into).collect();
    Stage {
        name: name.into(),
        program: program.into(),
        args,
        timeout,
    }
}

/// Absolute path of `name` on `PATH`.
fn which(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|d| d.join(name))
        .find(|p| executable(p))
}

fn executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// The stages over the existing controls; binaries they build live under `out/bin`.
fn plan(out: &Path, repo: &Path, saved: &Path, rustup: &Path, trs: &Path) -> Vec<Stage> {
    let src = repo.join("scripts/charon/replay_emitted");
    let bin = out.join("bin");
    let rs = |n: &str| src.join(format!("{n}.rs")).into_os_string();
    let mut fmt = ["run", TOOLCHAIN, "rustfmt", "--edition", "2024", "--check"]
        .map(OsString::from)
        .to_vec();
    fmt.extend(SOURCES.map(rs));
    let mut stages = vec![stage("fmt", rustup, fmt, MINUTE)];
    let rustc = |name: &str, extra: &[&str], source: &str, output: &str| {
        let mut args: Vec<OsString> = vec![
            "run".into(),
            "--name".into(),
            format!("panini1845-{name}").into(),
            "--class".into(),
            "interactive".into(),
            "--mem".into(),
            "2G".into(),
            "--cpus".into(),
            "2".into(),
            "--timeout".into(),
            "15".into(),
            "--dir".into(),
            out.into(),
            "--".into(),
            rustup.into(),
            "run".into(),
            TOOLCHAIN.into(),
            "rustc".into(),
            "--edition=2024".into(),
            "-Dwarnings".into(),
        ];
        args.extend(extra.iter().map(Into::into));
        args.extend([rs(source), "-o".into(), bin.join(output).into()]);
        stage(name, trs, args, 60 * MINUTE)
    };
    for n in ["env1837", "audit1833", "replay1833"] {
        stages.push(rustc(&format!("compile-{n}"), &[], n, n));
    }
    stages.push(rustc("compile-unit", &["--test"], "replay1833", "unit"));
    let audit = bin.join("audit1833");
    let archive = repo.join("docs/evidence/1816/pin-r1/vendor.tar.zst");
    let o = |p: &Path| p.as_os_str().to_owned();
    stages.extend([
        stage("unit", bin.join("unit"), Vec::<OsString>::new(), 2 * MINUTE),
        stage("audit", &audit, ["audit".into(), o(saved)], 5 * MINUTE),
        stage(
            "receipt-mutants",
            &audit,
            [
                "mutants".into(),
                o(saved),
                out.join("receipt-mutants").into(),
            ],
            10 * MINUTE,
        ),
        stage(
            "refusals",
            &audit,
            [
                "refusals".into(),
                bin.join("replay1833").into(),
                o(&archive),
                out.join("refusals").into(),
            ],
            5 * MINUTE,
        ),
        stage(
            "prerequisite-mutants",
            &audit,
            [
                "prerequisite-mutants".into(),
                o(repo),
                out.join("prerequisite-mutants").into(),
            ],
            60 * MINUTE,
        ),
        stage(
            "env-transport",
            bin.join("env1837"),
            [out.join("env-controls")],
            60 * MINUTE,
        ),
    ]);
    stages
}

/// Every executable that exists before the run (not built under `out`) must be absolute and
/// runnable now, so a bad path refuses before any output or scheduler admission.
fn preflight(stages: &[Stage], out: &Path) -> Result<(), String> {
    stages
        .iter()
        .filter(|s| !s.program.starts_with(out))
        .find(|s| !s.program.is_absolute() || !executable(&s.program))
        .map_or(Ok(()), |s| {
            Err(format!(
                "stage {}: missing executable {}",
                s.name,
                s.program.display()
            ))
        })
}

/// Cargo merges `.cargo/config{,.toml}` from every ancestor of its working directory (#1837 F1).
fn ancestor_cargo_config(out: &Path) -> Option<PathBuf> {
    out.ancestors()
        .flat_map(|a| ["config", "config.toml"].map(|n| a.join(".cargo").join(n)))
        .find(|c| c.symlink_metadata().is_ok())
}

/// Reserve `out` atomically: an existing, empty or dangling path refuses.
fn reserve(out: &Path) -> Result<(), String> {
    if !out.is_absolute() {
        return Err(format!("output must be absolute: {}", out.display()));
    }
    if let Some(c) = ancestor_cargo_config(out) {
        return Err(format!(
            "ancestor Cargo configuration present: {}",
            c.display()
        ));
    }
    fs::create_dir(out).map_err(|e| format!("output not fresh: {}: {e}", out.display()))
}

/// Run one stage with stdout/stderr to files; the status is `exit N`, `signal`, `timeout`
/// or `spawn-error: ...`.
fn run(s: &Stage, dir: &Path, cwd: &Path) -> std::io::Result<(String, u128)> {
    fs::create_dir(dir)?;
    let mut cmd = Command::new(&s.program);
    cmd.args(&s.args)
        .current_dir(cwd)
        .stdin(File::open("/dev/null")?)
        .stdout(File::create(dir.join("stdout"))?)
        .stderr(File::create(dir.join("stderr"))?);
    fs::write(dir.join("command"), format!("{cmd:?}\n"))?;
    let start = Instant::now();
    let status = match cmd.spawn() {
        Err(e) => format!("spawn-error: {e}"),
        Ok(mut child) => loop {
            if let Some(st) = child.try_wait()? {
                break st.code().map_or("signal".into(), |c| format!("exit {c}"));
            }
            if start.elapsed() > s.timeout {
                child.kill()?;
                child.wait()?;
                break "timeout".into();
            }
            sleep(Duration::from_millis(100));
        },
    };
    let ms = start.elapsed().as_millis();
    fs::write(dir.join("exit"), format!("{status}\n"))?;
    fs::write(dir.join("elapsed-ms"), format!("{ms}\n"))?;
    Ok((status, ms))
}

/// Run stages in order into the reserved `out`, each with working directory `cwd` (the
/// controls read repository-relative evidence); stop at the first status other than `exit 0`.
/// `RESULT.tsv` lists each run stage and ends with `PASS` or `FAIL <stage>`.
fn run_all(stages: &[Stage], out: &Path, cwd: &Path) -> std::io::Result<Option<String>> {
    fs::create_dir(out.join("bin"))?;
    let mut table = String::from("stage\tstatus\telapsed_ms\n");
    let mut failed = None;
    let total = Instant::now();
    for (i, s) in stages.iter().enumerate() {
        let (status, ms) = run(s, &out.join(format!("{:02}-{}", i + 1, s.name)), cwd)?;
        println!("{}: {status} ({ms} ms)", s.name);
        table += &format!("{}\t{status}\t{ms}\n", s.name);
        if status != "exit 0" {
            failed = Some(s.name.clone());
            break;
        }
    }
    table += &format!("total\t-\t{}\n", total.elapsed().as_millis());
    table += &failed
        .as_ref()
        .map_or("PASS\n".into(), |f| format!("FAIL {f}\n"));
    fs::write(out.join("RESULT.tsv"), table)?;
    Ok(failed)
}

fn main() -> ExitCode {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    let (out, repo, saved, rustup) = match args.as_slice() {
        [o, r, s] => (o, r, s, Path::new(RUSTUP)),
        [o, r, s, u] => (o, r, s, u.as_path()),
        _ => {
            eprintln!("usage: selfcheck1845 FRESH_OUT REPO SAVED_REPLAY_OUTPUT [RUSTUP]");
            return ExitCode::from(2);
        }
    };
    let Some(trs) = which("trs") else {
        eprintln!("refused: trs not on PATH");
        return ExitCode::from(2);
    };
    let stages = plan(out, repo, saved, rustup, &trs);
    if let Err(e) = preflight(&stages, out).and_then(|()| reserve(out)) {
        eprintln!("refused: {e}");
        return ExitCode::from(2);
    }
    match run_all(&stages, out, repo) {
        Ok(None) => {
            println!(
                "PASS {} stages; receipts in {}",
                stages.len(),
                out.display()
            );
            ExitCode::SUCCESS
        }
        Ok(Some(f)) => {
            eprintln!(
                "FAIL at stage {f}; earlier receipts kept in {}",
                out.display()
            );
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("FAIL writing receipts: {e}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(name: &str) -> PathBuf {
        let p = env::temp_dir().join(format!("selfcheck1845-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    /// This test binary as a portable stage: `--list` exits 0, an unknown flag does not.
    fn this(name: &str, arg: &str) -> Stage {
        stage(name, env::current_exe().unwrap(), [arg], MINUTE)
    }

    #[test]
    fn missing_executable_refuses_before_output() {
        let out = fresh("missing");
        let stages = [
            this("ok", "--list"),
            stage("gone", "/nonexistent/tool", ["x"], MINUTE),
        ];
        let e = preflight(&stages, &out).unwrap_err();
        assert!(e.contains("gone") && e.contains("/nonexistent/tool"), "{e}");
        let relative = [stage("rel", "bash", ["-c", "true"], MINUTE)];
        assert!(preflight(&relative, &out).is_err());
        assert!(!out.exists());
    }

    #[test]
    fn nonzero_stage_stops_and_keeps_earlier_receipts() {
        let out = fresh("nonzero");
        reserve(&out).unwrap();
        let stages = [
            this("first", "--list"),
            this("bad", "--no-such-flag"),
            this("never", "--list"),
        ];
        assert_eq!(
            run_all(&stages, &out, &out).unwrap().as_deref(),
            Some("bad")
        );
        let read = |p: &str| fs::read_to_string(out.join(p)).unwrap();
        assert_eq!(read("01-first/exit"), "exit 0\n");
        assert!(
            read("01-first/stdout")
                .contains("nonzero_stage_stops_and_keeps_earlier_receipts: test")
        );
        assert!(read("02-bad/exit").starts_with("exit ") && read("02-bad/exit") != "exit 0\n");
        assert!(!out.join("03-never").exists());
        assert!(read("RESULT.tsv").ends_with("FAIL bad\n"));
        fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn built_binary_missing_at_stage_time_is_a_spawn_error() {
        let out = fresh("spawn");
        reserve(&out).unwrap();
        let stages = [stage(
            "built",
            out.join("bin/absent"),
            Vec::<OsString>::new(),
            MINUTE,
        )];
        assert!(preflight(&stages, &out).is_ok());
        assert_eq!(
            run_all(&stages, &out, &out).unwrap().as_deref(),
            Some("built")
        );
        let exit = fs::read_to_string(out.join("01-built/exit")).unwrap();
        assert!(exit.starts_with("spawn-error"), "{exit}");
        fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn stages_run_in_the_given_working_directory() {
        let out = fresh("cwd");
        reserve(&out).unwrap();
        fs::write(out.join("marker"), "").unwrap();
        let ls = which("ls").expect("ls on PATH");
        let stages = [stage("ls", ls, ["marker"], MINUTE)];
        assert_eq!(run_all(&stages, &out, &out).unwrap(), None);
        let elsewhere = fresh("cwd-elsewhere");
        reserve(&elsewhere).unwrap();
        assert_eq!(
            run_all(&stages, &elsewhere, Path::new("/"))
                .unwrap()
                .as_deref(),
            Some("ls")
        );
        fs::remove_dir_all(&out).unwrap();
        fs::remove_dir_all(&elsewhere).unwrap();
    }

    #[test]
    fn existing_empty_dangling_and_relative_outputs_refuse() {
        let out = fresh("existing");
        fs::create_dir(&out).unwrap();
        fs::write(out.join("sentinel"), "keep").unwrap();
        assert!(reserve(&out).is_err());
        assert_eq!(fs::read_to_string(out.join("sentinel")).unwrap(), "keep");
        let dangling = fresh("dangling");
        std::os::unix::fs::symlink("/nonexistent/target", &dangling).unwrap();
        assert!(reserve(&dangling).is_err());
        assert!(reserve(Path::new("relative/out")).is_err());
        let configured = out.join("child");
        fs::create_dir_all(out.join(".cargo")).unwrap();
        fs::write(out.join(".cargo/config.toml"), "").unwrap();
        assert!(
            reserve(&configured)
                .unwrap_err()
                .contains(".cargo/config.toml")
        );
        assert!(!configured.exists());
        fs::remove_dir_all(&out).unwrap();
        fs::remove_file(&dangling).unwrap();
    }

    #[test]
    fn plan_covers_every_existing_control_once() {
        let out = Path::new("/o");
        let names: Vec<_> = plan(
            out,
            Path::new("/r"),
            Path::new("/s"),
            Path::new(RUSTUP),
            Path::new("/t"),
        )
        .into_iter()
        .map(|s| s.name)
        .collect();
        assert_eq!(
            names,
            [
                "fmt",
                "compile-env1837",
                "compile-audit1833",
                "compile-replay1833",
                "compile-unit",
                "unit",
                "audit",
                "receipt-mutants",
                "refusals",
                "prerequisite-mutants",
                "env-transport"
            ]
        );
    }
}
