//! Guarded reuse of #1816's diagnostic; hashes are sampled identities, not attestation.
use std::{
    collections::BTreeSet,
    env, fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const BASE: &str = "../../../docs/evidence/1816/";
const DIGEST: &str = "36d5ffc58a207b850405b34668e1d8a261aaf7ec1006592e3d37c614f291329d";
const TOOLS: &str = include_str!("../../../docs/evidence/1816/pin-r1/tools.before.sha256");
const SOURCES: &str = include_str!("../../../docs/evidence/1816/pin-r1/path-sources.before.sha256");
const PACKAGES: &str = include_str!("../../../docs/evidence/1816/compiled-packages.tsv");
const GRAPH: &str = include_str!("graph1816.rs");
const RECORDER: &str = include_str!("rustc1816.rs");
const LOCK: &str = include_str!("../../../docs/evidence/1816/capture-r2/identity/Cargo.lock");
const IDENTITY: &str =
    include_str!("../../../docs/evidence/1813/owned-r2/fixtures/identity/src/lib.rs");
const NEGATION: &str =
    include_str!("../../../docs/evidence/1813/owned-r2/fixtures/identity_negation/src/lib.rs");
const SUMMARY: &str = "fixture\tformal_exit\tassertion\tpostcondition\tinternal\tinvalid\nidentity\t0\tfalse\tfalse\tfalse\tfalse\nidentity_negation\t101\ttrue\tfalse\tfalse\tfalse\n";
const TOOLCHAIN: &str = "nightly-2026-08-15";
const RUSTUP: &str = "/nix/store/90ljbla2hjxx5w372fcwsl82i5pvn771-rustup-1.29.0/bin/rustup";

fn require(ok: bool, reason: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(reason.into()) }
}
fn write_new(path: &Path, data: impl AsRef<[u8]>) -> Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(data.as_ref())?;
    Ok(())
}
fn output(cmd: &mut Command) -> Result<Vec<u8>> {
    let result = cmd.output()?;
    require(
        result.status.success(),
        &format!("{cmd:?}: {}", String::from_utf8_lossy(&result.stderr)),
    )?;
    Ok(result.stdout)
}
fn hash(path: &Path) -> Result<String> {
    // Hash stdin so filenames (spaces, backslashes) never alter checksum syntax.
    let child = Command::new("sha256sum")
        .stdin(fs::File::open(path)?)
        .stdout(Stdio::piped())
        .spawn()?;
    let result = child.wait_with_output()?;
    require(result.status.success(), "sha256sum failed")?;
    Ok(String::from_utf8(result.stdout)?[..64].into())
}
fn check_manifest(manifest: &str) -> Result<usize> {
    let mut paths = BTreeSet::new();
    for line in manifest.lines() {
        let (digest, path) = line.split_once("  ").ok_or("bad hash row")?;
        require(
            digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()),
            "bad digest",
        )?;
        require(
            Path::new(path).is_absolute() && paths.insert(path),
            "duplicate or relative prerequisite",
        )?;
        require(
            hash(Path::new(path))? == digest,
            &format!("prerequisite hash mismatch: {path}"),
        )?;
    }
    require(!paths.is_empty(), "empty prerequisite manifest")?;
    Ok(paths.len())
}
fn prerequisites() -> Result<()> {
    require(
        check_manifest(TOOLS)? == 5 && check_manifest(SOURCES)? == 50,
        "unexpected prerequisite count",
    )
}
fn fresh_path(path: &Path) -> Result<PathBuf> {
    require(path.is_absolute(), "absolute output required")?;
    require(
        path.to_str()
            .is_some_and(|s| !s.chars().any(char::is_control)),
        "UTF-8 output without control characters required",
    )?;
    require(
        path.components()
            .all(|c| matches!(c, Component::RootDir | Component::Normal(_))),
        "normal output path required",
    )?;
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        _ => return Err("output already exists or is inaccessible".into()),
    }
    let parent = path.parent().ok_or("no output parent")?.canonicalize()?;
    let out = parent.join(path.file_name().ok_or("no output name")?);
    no_ancestor_cargo_config(&out)?;
    Ok(out)
}
/// Cargo merges `.cargo/config{,.toml}` from every cwd ancestor over `$CARGO_HOME`'s,
/// so an isolated home alone does not isolate configuration (#1837).
fn no_ancestor_cargo_config(path: &Path) -> Result<()> {
    for dir in path.ancestors() {
        for name in ["config", "config.toml"] {
            let file = dir.join(".cargo").join(name);
            require(
                matches!(fs::symlink_metadata(&file), Err(e) if e.kind() == io::ErrorKind::NotFound),
                &format!(
                    "ancestor Cargo configuration present or unreadable: {}",
                    file.display()
                ),
            )?;
        }
    }
    Ok(())
}
fn archive_entries(list: &str) -> Result<()> {
    require(!list.is_empty(), "empty archive")?;
    for name in list.lines() {
        require(
            name == "vendor/" || name.starts_with("vendor/"),
            "archive outside vendor",
        )?;
        require(
            !name.split('/').any(|part| matches!(part, "." | ".."))
                && Path::new(name)
                    .components()
                    .all(|c| matches!(c, Component::Normal(_))),
            "unsafe archive path",
        )?;
    }
    Ok(())
}
fn toml_path(path: &Path) -> Result<String> {
    Ok(format!(
        "\"{}\"",
        path.to_str()
            .ok_or("UTF-8 path required")?
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
    ))
}
fn record(cmd: &mut Command, root: &Path, name: &str) -> Result<()> {
    write_new(&root.join(format!("{name}.command")), format!("{cmd:?}\n"))?;
    let result = cmd.output()?;
    write_new(&root.join(format!("{name}.stdout")), &result.stdout)?;
    write_new(&root.join(format!("{name}.stderr")), &result.stderr)?;
    write_new(
        &root.join(format!("{name}.exit")),
        format!("{}\n", result.status.code().unwrap_or(-1)),
    )?;
    require(
        result.status.success(),
        &format!("{name} failed; inspect retained logs"),
    )
}
fn trs(work: &Path, name: &str) -> Command {
    let mut cmd = Command::new("trs");
    cmd.args([
        "run",
        "--name",
        name,
        "--class",
        "interactive",
        "--mem",
        "2G",
        "--cpus",
        "2",
        "--timeout",
        "20",
        "--dir",
    ])
    .arg(work)
    .args(["--env", &format!("RUSTUP_TOOLCHAIN={TOOLCHAIN}")]);
    cmd
}
fn packages(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}
fn captured_packages(capture: &Path, negation: &Path) -> Result<(BTreeSet<String>, usize)> {
    let mut packages = BTreeSet::new();
    let mut count = 0;
    let mut failures = 0;
    for row in fs::read_dir(capture)? {
        let dir = row?.path();
        let code = fs::read_to_string(dir.join("exit.txt"))?;
        require(code == "0\n" || code == "1\n", "unexpected compiler exit")?;
        if code == "1\n" {
            require(
                fs::read_to_string(dir.join("cwd.txt"))?
                    == negation.to_str().ok_or("UTF-8 negation path")?,
                "compiler failed outside negation fixture",
            )?;
            failures += 1;
        }
        let context = fs::read_to_string(dir.join("env.txt"))?;
        let value = |key: &str| {
            context.lines().find_map(|l| {
                l.strip_prefix(&format!("{key}=Some(\""))?
                    .strip_suffix("\")")
            })
        };
        require(
            code == "0\n"
                || (value("CARGO_PKG_NAME") == Some("vec1813_identity")
                    && value("CARGO_PKG_VERSION") == Some("0.1.0")),
            "failed compiler lacks negation package identity",
        )?;
        if let (Some(name), Some(version)) = (value("CARGO_PKG_NAME"), value("CARGO_PKG_VERSION")) {
            require(
                code == "0\n" || name == "vec1813_identity",
                "dependency compiler failed",
            )?;
            packages.insert(format!("{name}\t{version}"));
        }
        // Missing byte argv or hash receipts are never accepted as a completed capture.
        require(
            fs::metadata(dir.join("argv.bin"))?.len() > 0
                && fs::metadata(dir.join("inputs.sha256"))?.len() > 0,
            "empty compiler receipt",
        )?;
        count += 1;
    }
    require(
        count > 0 && failures == 1,
        "expected exactly one failed negation compiler record",
    )?;
    Ok((packages, count))
}
fn audit(out: &Path) -> Result<()> {
    let replay = out.join("work/docs/evidence/1816/replay");
    require(
        fs::read_to_string(replay.join("summary.tsv"))? == SUMMARY,
        "wrong diagnostic summary",
    )?;
    let mut cargo_packages = BTreeSet::new();
    for (name, expected, code) in [
        ("identity", IDENTITY, "0\n"),
        ("identity_negation", NEGATION, "101\n"),
    ] {
        let dir = replay.join(name);
        require(
            fs::read_to_string(dir.join("src/lib.rs"))? == expected,
            "fixture changed",
        )?;
        require(
            fs::read_to_string(dir.join("formal.exit"))? == code,
            "wrong checker exit",
        )?;
        let stderr = fs::read_to_string(dir.join("formal.stderr"))?;
        require(
            !stderr.contains("[Prusti: internal error]")
                && !stderr.contains("[Prusti: invalid specification]")
                && !stderr.contains("postcondition might not hold"),
            "unrelated diagnostic",
        )?;
        if name == "identity_negation" {
            require(
                stderr.contains("src/lib.rs:9:20")
                    && stderr.contains("prusti_assert!(out.len() < entry);")
                    && stderr.matches("[Prusti: verification error]").count() == 1,
                "negation failed at wrong assertion",
            )?;
        } else {
            require(
                !stderr.contains("[Prusti: verification error]"),
                "identity verification error",
            )?;
        }
        for line in stderr.lines() {
            let words: Vec<_> = line.split_whitespace().collect();
            if words.len() >= 3 && matches!(words[0], "Checking" | "Compiling") {
                cargo_packages.insert(format!(
                    "{}\t{}",
                    words[1],
                    words[2].strip_prefix('v').ok_or("bad Cargo version")?
                ));
            }
        }
    }
    let (recorded, count) =
        captured_packages(&out.join("compiler"), &replay.join("identity_negation"))?;
    require(
        recorded == packages(PACKAGES) && cargo_packages == recorded && recorded.len() == 15,
        "compiled package set differs from baseline",
    )?;
    prerequisites()?;
    write_new(
        &out.join("packages.tsv"),
        format!("{}\n", recorded.into_iter().collect::<Vec<_>>().join("\n")),
    )?;
    write_new(
        &out.join("ACCEPTED.txt"),
        format!(
            "diagnostic only: identity0; intended semantic-negation101; 15versions; {count}compiler records; 55prerequisite readbacks agree\n"
        ),
    )?;
    Ok(())
}
fn replay(archive: &Path, requested: &Path) -> Result<()> {
    let started = Instant::now();
    let out = fresh_path(requested)?;
    require(hash(archive)? == DIGEST, "archive hash mismatch")?;
    prerequisites()?;
    let listing = String::from_utf8(output(Command::new("tar").arg("-tf").arg(archive))?)?;
    archive_entries(&listing)?;
    let verbose = String::from_utf8(output(Command::new("tar").arg("-tvf").arg(archive))?)?;
    require(
        verbose
            .lines()
            .all(|l| matches!(l.as_bytes().first(), Some(b'-' | b'd'))),
        "archive contains links or special files",
    )?;
    // create_dir is the atomic reservation; never reopen or clean an existing output.
    fs::create_dir(&out)?;
    write_new(&out.join("tools.sha256"), TOOLS)?;
    write_new(&out.join("path-sources.sha256"), SOURCES)?;
    fs::copy(archive, out.join("vendor.tar.zst"))?;
    require(
        hash(&out.join("vendor.tar.zst"))? == DIGEST,
        "archive changed during copy",
    )?;
    output(
        Command::new("tar")
            .args(["--no-same-owner", "--no-same-permissions", "-xf"])
            .arg(out.join("vendor.tar.zst"))
            .arg("-C")
            .arg(&out),
    )?;
    let work = out.join("work");
    fs::create_dir(&work)?;
    for d in ["bin", "compiler", "cargo-home"] {
        fs::create_dir(out.join(d))?;
    }
    let evidence = work.join("docs/evidence/1816");
    fs::create_dir_all(&evidence)?;
    for (name, source) in [("identity", IDENTITY), ("identity_negation", NEGATION)] {
        let dir = work
            .join("docs/evidence/1813/owned-r2/fixtures")
            .join(name)
            .join("src");
        fs::create_dir_all(&dir)?;
        write_new(&dir.join("lib.rs"), source)?;
    }
    write_new(&out.join("seed.lock"), LOCK)?;
    write_new(
        &out.join("cargo-home/config.toml"),
        format!(
            "[source.crates-io]\nreplace-with=\"vendored-sources\"\n[source.vendored-sources]\ndirectory={}\n",
            toml_path(&out.join("vendor"))?
        ),
    )?;
    for (name, source) in [("graph1816", GRAPH), ("rustc1816", RECORDER)] {
        write_new(&out.join(format!("bin/{name}.rs")), source)?;
        let mut cmd = trs(&work, &format!("panini1833-build-{name}"));
        cmd.args([
            "--",
            RUSTUP,
            "run",
            TOOLCHAIN,
            "rustc",
            "--edition=2024",
            "-Dwarnings",
        ])
        .arg(out.join(format!("bin/{name}.rs")))
        .arg("-o")
        .arg(out.join(format!("bin/{name}")));
        record(&mut cmd, &out, &format!("build-{name}"))?;
    }
    prerequisites()?;
    no_ancestor_cargo_config(&work)?;
    let mut cmd = trs(&work, "panini1833-offline");
    for (key, value) in [
        ("CARGO_HOME", out.join("cargo-home")),
        ("GRAPH_SEED_LOCK", out.join("seed.lock")),
        ("SCRATCH_ROOT", out.join("target")),
        ("RUSTC_WRAPPER", out.join("bin/rustc1816")),
        ("RUSTC1816_DIR", out.join("compiler")),
    ] {
        cmd.arg("--env").arg(format!("{key}={}", value.display()));
    }
    cmd.args(["--env", "CARGO_NET_OFFLINE=true", "--env", "PRUSTI_CHECK_OVERFLOWS=true", "--env", "PATH=/run/current-system/sw/bin:/etc/profiles/per-user/sahasta/bin:/home/sahasta/.cargo/bin:/usr/bin:/bin", "--"])
        .arg(out.join("bin/graph1816")).args(["offline", "replay"]);
    record(&mut cmd, &out, "capture")?;
    audit(&out)?;
    write_new(
        &out.join("elapsed-ms.txt"),
        format!("{}\n", started.elapsed().as_millis()),
    )?;
    println!("{}", fs::read_to_string(out.join("ACCEPTED.txt"))?);
    Ok(())
}
fn main() {
    // Environment overrides must not select a different compiler/configuration.
    for (key, _) in env::vars_os() {
        let k = key.to_string_lossy();
        if k.starts_with("PRUSTI_")
            || k.starts_with("GRAPH_")
            || k.starts_with("CARGO_")
            || k.starts_with("RUSTC")
        {
            // This program is single-threaded; no environment references are retained.
            unsafe {
                env::remove_var(key);
            }
        }
    }
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [out, archive] => replay(Path::new(archive), Path::new(out)),
        _ => Err(format!("usage: replay1833 ABSOLUTE_FRESH_OUTPUT ARCHIVE\narchive baseline: {BASE}pin-r1/vendor.tar.zst (relative to source)").into()),
    };
    if let Err(error) = result {
        eprintln!("replay1833: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::fs::symlink, time::SystemTime};
    fn temp() -> PathBuf {
        let dir = env::temp_dir().join(format!(
            "replay1833-test-{}-{}",
            std::process::id(),
            SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        dir
    }
    #[test]
    fn existing_empty_and_dangling_outputs_refuse() {
        let d = temp();
        assert!(fresh_path(&d).is_err());
        let link = d.join("link");
        symlink(d.join("absent"), &link).unwrap();
        assert!(fresh_path(&link).is_err());
        assert!(fresh_path(&d.join("fresh with spaces")).is_ok());
        assert!(fresh_path(&d.join("../escape")).is_err());
        assert!(fresh_path(Path::new("relative")).is_err());
        assert!(fresh_path(&d.join("new\nline")).is_err());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn ancestor_cargo_config_refuses() {
        let d = temp();
        let out = d.join("fresh");
        assert!(fresh_path(&out).is_ok());
        fs::create_dir(d.join(".cargo")).unwrap();
        for name in ["config", "config.toml"] {
            let file = d.join(".cargo").join(name);
            fs::write(&file, "[build]\nrustflags = [\"--cfg\", \"foreign\"]\n").unwrap();
            assert!(fresh_path(&out).is_err());
            assert!(no_ancestor_cargo_config(&out.join("work")).is_err());
            fs::remove_file(&file).unwrap();
            symlink(d.join("absent"), &file).unwrap();
            assert!(fresh_path(&out).is_err(), "dangling {name}");
            fs::remove_file(&file).unwrap();
        }
        assert!(fresh_path(&out).is_ok() && !out.exists());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn manifest_requires_actual_identity_and_unique_absolute_paths() {
        let d = temp();
        let p = d.join("file");
        fs::write(&p, b"baseline").unwrap();
        let row = format!("{}  {}\n", hash(&p).unwrap(), p.display());
        assert_eq!(check_manifest(&row).unwrap(), 1);
        fs::write(&p, b"changed").unwrap();
        assert!(check_manifest(&row).is_err());
        fs::remove_file(&p).unwrap();
        assert!(check_manifest(&row).is_err());
        fs::write(&p, b"baseline").unwrap();
        assert!(check_manifest(&row.repeat(2)).is_err());
        for m in [
            "",
            "bad",
            "00  /file",
            &format!("{}  relative\n", "0".repeat(64)),
        ] {
            assert!(check_manifest(m).is_err());
        }
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn archive_paths_do_not_escape_and_config_quotes_paths() {
        archive_entries("vendor/\nvendor/pkg/src/lib.rs\n").unwrap();
        for text in [
            "",
            "/vendor/file",
            "vendor/../escape",
            "elsewhere/file",
            "vendor/./file",
            "vendor//../file",
        ] {
            assert!(archive_entries(text).is_err(), "{text}");
        }
        assert_eq!(
            toml_path(Path::new("/tmp/a \"b\\c")).unwrap(),
            "\"/tmp/a \\\"b\\\\c\""
        );
    }
    #[test]
    fn compiler_one_is_only_the_negation_not_cargo_101() {
        let d = temp();
        let capture = d.join("compiler");
        fs::create_dir(&capture).unwrap();
        let row = capture.join("row");
        fs::create_dir(&row).unwrap();
        let negation = d.join("negation");
        fs::write(row.join("cwd.txt"), negation.to_str().unwrap()).unwrap();
        fs::write(
            row.join("env.txt"),
            "CARGO_PKG_NAME=Some(\"vec1813_identity\")\nCARGO_PKG_VERSION=Some(\"0.1.0\")\n",
        )
        .unwrap();
        fs::write(row.join("argv.bin"), b"compiler\0").unwrap();
        fs::write(row.join("inputs.sha256"), b"receipt").unwrap();
        fs::write(row.join("exit.txt"), b"1\n").unwrap();
        assert_eq!(captured_packages(&capture, &negation).unwrap().1, 1);
        for code in ["0\n", "101\n", "7\n"] {
            fs::write(row.join("exit.txt"), code).unwrap();
            assert!(captured_packages(&capture, &negation).is_err());
        }
        fs::write(row.join("exit.txt"), "1\n").unwrap();
        assert!(captured_packages(&capture, &d.join("wrong")).is_err());
        fs::write(
            row.join("env.txt"),
            "CARGO_PKG_NAME=None\nCARGO_PKG_VERSION=None\n",
        )
        .unwrap();
        assert!(captured_packages(&capture, &negation).is_err());
        fs::remove_dir_all(d).unwrap();
    }
}
