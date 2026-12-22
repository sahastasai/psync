//! Independent receipt and refusal checks; no production-tool code is imported.
use std::{
    collections::BTreeSet,
    env, fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}
fn check(root: &Path) {
    let run = root.join("work/docs/evidence/1816/replay");
    assert_eq!(
        read(run.join("summary.tsv")),
        "fixture\tformal_exit\tassertion\tpostcondition\tinternal\tinvalid\nidentity\t0\tfalse\tfalse\tfalse\tfalse\nidentity_negation\t101\ttrue\tfalse\tfalse\tfalse\n"
    );
    let expected: BTreeSet<_> = include_str!("../../../docs/evidence/1816/compiled-packages.tsv")
        .lines()
        .map(str::to_owned)
        .collect();
    let mut cargo = BTreeSet::new();
    for (name, code) in [("identity", "0\n"), ("identity_negation", "101\n")] {
        let d = run.join(name);
        assert_eq!(read(d.join("formal.exit")), code);
        let old = Path::new("docs/evidence/1813/owned-r2/fixtures")
            .join(name)
            .join("src/lib.rs");
        assert_eq!(read(d.join("src/lib.rs")), read(old));
        let log = read(d.join("formal.stderr"));
        for forbidden in [
            "[Prusti: internal error]",
            "[Prusti: invalid specification]",
            "postcondition might not hold",
        ] {
            assert!(!log.contains(forbidden));
        }
        let errors = log.matches("[Prusti: verification error]").count();
        assert_eq!(errors, usize::from(name == "identity_negation"));
        if errors == 1 {
            assert!(
                log.contains(" --> src/lib.rs:9:20\n")
                    && log.contains("prusti_assert!(out.len() < entry);")
            );
        }
        for line in log.lines() {
            let fields: Vec<_> = line.split_whitespace().collect();
            if fields.len() > 2 && ["Compiling", "Checking"].contains(&fields[0]) {
                cargo.insert(format!(
                    "{}\t{}",
                    fields[1],
                    fields[2].strip_prefix('v').unwrap()
                ));
            }
        }
        let mut calls = BTreeSet::new();
        for entry in fs::read_dir(d.join("capture")).unwrap() {
            let call = entry.unwrap().path();
            let context = read(call.join("context.txt"));
            assert!(context.contains("PRUSTI_CHECK_OVERFLOWS=Some(\"true\")"));
            assert!(context.contains("CARGO_NET_OFFLINE=Some(\"true\")"));
            let arguments = read(call.join("args.txt"));
            let mode = arguments.lines().next().unwrap();
            assert!(["tree", "check"].contains(&mode));
            assert!(calls.insert(mode.to_owned()));
            if mode == "check" {
                assert!(arguments.contains("--offline\n--locked\n"));
            }
            assert_eq!(read(call.join("before.toml")), read(d.join("Cargo.toml")));
            assert_eq!(read(call.join("after.toml")), read(d.join("Cargo.toml")));
        }
        assert_eq!(
            calls,
            BTreeSet::from(["tree".to_owned(), "check".to_owned()])
        );
    }
    let mut recorded = BTreeSet::new();
    let mut n = 0;
    let mut failed = 0;
    for entry in fs::read_dir(root.join("compiler")).unwrap() {
        let d = entry.unwrap().path();
        let log = read(d.join("env.txt"));
        let get = |k: &str| {
            log.lines()
                .find_map(|l| l.strip_prefix(&format!("{k}=Some(\""))?.strip_suffix("\")"))
        };
        if let Some(name) = get("CARGO_PKG_NAME") {
            recorded.insert(format!("{}\t{}", name, get("CARGO_PKG_VERSION").unwrap()));
        }
        let code = read(d.join("exit.txt"));
        assert!(["0\n", "1\n"].contains(&code.as_str()));
        if code == "1\n" {
            assert_eq!(get("CARGO_PKG_NAME"), Some("vec1813_identity"));
            // Cwd must end in the exact negation fixture; receipts may be copied for mutation checks.
            assert!(
                read(d.join("cwd.txt"))
                    .ends_with("/work/docs/evidence/1816/replay/identity_negation")
            );
            failed += 1;
        }
        let argv = fs::read(d.join("argv.bin")).unwrap();
        assert_eq!(argv.last(), Some(&0));
        let hashes = read(d.join("inputs.sha256"));
        let first = hashes.lines().next().unwrap();
        let (digest, compiler) = first.split_once("  ").unwrap();
        assert!(
            [
                "4f3e775d2d68b2474547964fc9db42d330cac05872539a77df41a72f3f3e768a",
                "2080c4d71e1a81a0a9de301bf78e92ef5e8ba7876c6892d4fd4919bc7e7cacd9",
            ]
            .contains(&digest)
        );
        assert_eq!(compiler.as_bytes(), argv.split(|&b| b == 0).next().unwrap());
        n += 1;
    }
    assert!(n > 0);
    assert_eq!(failed, 1);
    assert_eq!(recorded, expected);
    assert_eq!(cargo, expected);
    for (name, baseline) in [
        ("tools.sha256", "tools.before.sha256"),
        ("path-sources.sha256", "path-sources.before.sha256"),
    ] {
        assert_eq!(
            read(root.join(name)),
            read(Path::new("docs/evidence/1816/pin-r1").join(baseline))
        );
        let status = Command::new("sha256sum")
            .args(["-c"])
            .arg(root.join(name))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
    }
    let config = read(root.join("cargo-home/config.toml"));
    assert!(config.contains("replace-with=\"vendored-sources\""));
    assert_eq!(fs::read_dir(root.join("vendor")).unwrap().count(), 24);
    assert!(read(root.join("ACCEPTED.txt")).contains("15versions"));
    println!(
        "PASS independent audit: {n}compiler receipts,15versions,2exact diagnostics,4offline overflow contexts,55hash readbacks"
    );
}
fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for row in fs::read_dir(from).unwrap() {
        let row = row.unwrap();
        let dst = to.join(row.file_name());
        if row.file_type().unwrap().is_dir() {
            copy_tree(&row.path(), &dst);
        } else {
            fs::copy(row.path(), dst).unwrap();
        }
    }
}
fn mutants(root: &Path, scratch: &Path) {
    fs::create_dir(scratch).unwrap();
    let base = scratch.join("base");
    fs::create_dir(&base).unwrap();
    // Retain only receipts needed for audit, no targets or compiled tools.
    for name in ["work", "compiler", "cargo-home", "vendor"] {
        copy_tree(&root.join(name), &base.join(name));
    }
    for name in ["tools.sha256", "path-sources.sha256", "ACCEPTED.txt"] {
        fs::copy(root.join(name), base.join(name)).unwrap();
    }
    let exe = env::current_exe().unwrap();
    let positive = Command::new(&exe).arg("audit").arg(&base).output().unwrap();
    assert!(
        positive.status.success(),
        "{}",
        String::from_utf8_lossy(&positive.stderr)
    );
    let run = base.join("work/docs/evidence/1816/replay");
    let record = fs::read_dir(base.join("compiler"))
        .unwrap()
        .map(|r| r.unwrap().path())
        .find(|p| {
            read(p.join("inputs.sha256")).starts_with("4f3e775d")
                && read(p.join("exit.txt")) == "0\n"
        })
        .unwrap();
    let context = fs::read_dir(run.join("identity/capture"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join("context.txt");
    let cases = [
        (
            run.join("summary.tsv"),
            "identity_negation\t101",
            "identity_negation\t0",
        ),
        (
            run.join("identity_negation/formal.stderr"),
            "src/lib.rs:9:20",
            "src/lib.rs:8:20",
        ),
        (
            run.join("identity_negation/formal.stderr"),
            "prusti_assert!(out.len() < entry);",
            "prusti_assert!(false);",
        ),
        (
            run.join("identity/src/lib.rs"),
            "pub fn f",
            "pub fn changed",
        ),
        (
            context.clone(),
            "PRUSTI_CHECK_OVERFLOWS=Some(\"true\")",
            "PRUSTI_CHECK_OVERFLOWS=Some(\"false\")",
        ),
        (
            context,
            "CARGO_NET_OFFLINE=Some(\"true\")",
            "CARGO_NET_OFFLINE=Some(\"false\")",
        ),
        (record.join("exit.txt"), "0", "7"),
        (record.join("inputs.sha256"), "4f3e775d", "00000000"),
        (
            run.join("identity/formal.stderr"),
            "Checking vec1813_identity v0.1.0",
            "Checking vec1813_identity v9.9.9",
        ),
        (base.join("tools.sha256"), "7e123b4b", "00000000"),
    ];
    for (i, (file, old, new)) in cases.iter().enumerate() {
        let before = read(file);
        assert!(before.contains(old), "mutant{i} has no match");
        fs::write(file, before.replacen(old, new, 1)).unwrap();
        let result = Command::new(&exe).arg("audit").arg(&base).output().unwrap();
        fs::write(scratch.join(format!("mutant{i}.stderr")), &result.stderr).unwrap();
        assert!(!result.status.success(), "mutant{i} escaped");
        fs::write(file, before).unwrap();
    }
    println!(
        "PASS independent audit positive and{}corrupt-receipt controls",
        cases.len()
    );
}
fn refusals(tool: &Path, archive: &Path, scratch: &Path) {
    fs::create_dir(scratch).unwrap();
    let existing = scratch.join("existing");
    fs::create_dir(&existing).unwrap();
    fs::write(existing.join("sentinel"), b"keep").unwrap();
    let link = scratch.join("dangling");
    symlink(scratch.join("absent"), &link).unwrap();
    let bad = scratch.join("wrong.tar.zst");
    fs::write(&bad, b"wrong archive").unwrap();
    for (i, (out, arc, reason)) in [
        (
            existing.clone(),
            archive.to_owned(),
            "output already exists",
        ),
        (link, archive.to_owned(), "output already exists"),
        (scratch.join("fresh"), bad, "archive hash mismatch"),
        (
            PathBuf::from("relative"),
            archive.to_owned(),
            "absolute output required",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let result = Command::new(tool).arg(&out).arg(arc).output().unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&result.stderr).contains(reason));
        fs::write(scratch.join(format!("refuse{i}.stderr")), result.stderr).unwrap();
    }
    assert_eq!(read(existing.join("sentinel")), "keep");
    assert_eq!(fs::read_dir(existing).unwrap().count(), 1);
    assert!(!scratch.join("fresh").exists());
    assert!(!scratch.join("absent").exists());
    println!(
        "PASS existing/dangling/wrong-archive/relative-output controls; sentinel preserved, no fresh output created"
    );
}
fn prerequisite_mutants(repo: &Path, scratch: &Path) {
    fs::create_dir(scratch).unwrap();
    let source_dir = repo.join("scripts/charon/replay_emitted");
    let source = read(source_dir.join("replay1833.rs"));
    let rustup = "/nix/store/90ljbla2hjxx5w372fcwsl82i5pvn771-rustup-1.29.0/bin/rustup";
    for (constant, file) in [
        ("TOOLS", "tools.before.sha256"),
        ("SOURCES", "path-sources.before.sha256"),
    ] {
        let manifest = read(repo.join("docs/evidence/1816/pin-r1").join(file));
        let mut changed = manifest.clone();
        changed.replace_range(..1, if manifest.starts_with('0') { "1" } else { "0" });
        let declaration = format!(
            "const {constant}: &str = include_str!(\"../../../docs/evidence/1816/pin-r1/{file}\");"
        );
        assert!(source.contains(&declaration));
        let mutant = source
            .replace(
                &declaration,
                &format!("const {constant}: &str = {changed:?};"),
            )
            .replace(
                "include_str!(\"",
                &format!("include_str!(\"{}/", source_dir.display()),
            );
        let path = scratch.join(format!("mutant-{constant}.rs"));
        fs::write(&path, mutant).unwrap();
        let binary = scratch.join(format!("mutant-{constant}"));
        let compile = Command::new("trs")
            .args([
                "run",
                "--name",
                "panini1833-prereq-mutant",
                "--class",
                "interactive",
                "--mem",
                "2G",
                "--cpus",
                "2",
                "--timeout",
                "15",
                "--dir",
            ])
            .arg(repo)
            .args([
                "--",
                rustup,
                "run",
                "nightly-2026-08-15",
                "rustc",
                "--edition=2024",
                "-Dwarnings",
                "--crate-name",
                "prerequisite_mutant",
            ])
            .arg(&path)
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        fs::write(
            scratch.join(format!("compile-{constant}.stdout")),
            &compile.stdout,
        )
        .unwrap();
        fs::write(
            scratch.join(format!("compile-{constant}.stderr")),
            &compile.stderr,
        )
        .unwrap();
        assert!(
            compile.status.success(),
            "mutant compile failed; inspect retained logs"
        );
        let output = scratch.join(format!("refused-{constant}"));
        let result = Command::new(&binary)
            .arg(&output)
            .arg(repo.join("docs/evidence/1816/pin-r1/vendor.tar.zst"))
            .output()
            .unwrap();
        fs::write(
            scratch.join(format!("refuse-{constant}.stderr")),
            &result.stderr,
        )
        .unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&result.stderr).contains("prerequisite hash mismatch"));
        assert!(
            !output.exists(),
            "bad prerequisite reached output preparation/verifier startup"
        );
    }
    println!(
        "PASS compiled tool-hash and local-source-hash mutants refused before output creation; installed files unchanged"
    );
}
fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["audit", root] => check(Path::new(root)),
        ["prerequisite-mutants", repo, scratch] => {
            prerequisite_mutants(Path::new(repo), Path::new(scratch))
        }
        ["mutants", root, scratch] => mutants(Path::new(root), Path::new(scratch)),
        ["refusals", tool, archive, scratch] => {
            refusals(Path::new(tool), Path::new(archive), Path::new(scratch))
        }
        _ => panic!(
            "usage: audit1833 audit OUTPUT | mutants OUTPUT FRESH_SCRATCH | refusals TOOL ARCHIVE FRESH_SCRATCH"
        ),
    }
}
