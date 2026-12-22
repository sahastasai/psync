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
const TOOLS: &str = include_str!("/home/sahasta/.local/state/autonomous-lanes/slot-work/edf-panini/replay-1833/scripts/charon/replay_emitted/../../../docs/evidence/1816/pin-r1/tools.before.sha256");
const SOURCES: &str = "0e08d71a0dcbc063b44a5b52f0b5dac697662fafe58d1428760278691ac59095  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/Cargo.toml\nec7339047f25c9aa8a78b0f9829cb3f3608ade8cc0ee20ce619d3c9707d37eac  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts-proc-macros/Cargo.toml\n427d0b53f7447a3bfa7142d5d2a3b00ff08afb7292d772e0ab27edd923b54824  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts-proc-macros/Prusti.toml\n907070b579434be3c2262d0f947c532aa0dda2b0506328494a956307fb67fe32  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts-proc-macros/README.md\nca429689090c57d8a474980ba58c7d3c9a882b0a73cd5b3abb2c8bb959e2bb1e  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts-proc-macros/src/lib.rs\nfa47fa19f1d2bd34bcd4aa1a31d4411a24934a847d789f8a6e9212f234336dc6  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/Prusti.toml\ned9b7138a7601029b35fcbeb677b16ae86cc3b530d442f3a644b4e6d015df888  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/README.md\nefd69ddc5cb71488f4ff9d4bf93313c8b86ced1dd4517840b6b966981696efd1  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/alloc_spec/boxed.rs\n850e6245cb0cfbec15142a539fa9ccef0a2dcbd84b462407b868f0f473798090  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/alloc_spec/mod.rs\nc9ebd1a3844668328d201ac4121f3411f6fa2ba40a1c9d0319d466c60ae3e5c6  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/alloc_spec/vec.rs\n175b362f133cbd51fa9cf0cb83c3bf45d393cc14dfee166627f5daf28e6ebd62  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/core_spec/default.rs\n772b82db1a2144406b1f3475fed5000bfd099dd6147c426a1867b17ec3e5d872  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/core_spec/eq.rs\n69e19a910e89f81a56cc8c9599aa6f45c980be1b576093aac7b966a5699fe7cf  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/core_spec/float.rs\n7176023c09fccc3f29486f72fdb9a1d4dd232293d0761220771d73f09a4351d6  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/core_spec/mod.rs\n8e389a41ec83ee84de570c6ee94e12b6c67e769e6ed92e92127f5dac8f6c82dc  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/core_spec/ord.rs\n9178f3fc89a9529c49281f391dd37546e91f9d44fae4dc00c759c09585ca96f4  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/core_spec/panicking.rs\nddc1de5e52554820fb443624b93ddc55d2a7bd49de10582e9e6349d6dd67b63a  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/core_spec/range.rs\ne1d54c65171de8763f3f2d6d908a34df3cf785bf5bbc83da32d0f745cba86a3e  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/core_spec/result.rs\nc45ed0551536a7086a79d5a83f3de14a2ed41fce12edd6fc4be97d56e533336b  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/core_spec/slice.rs\n96d6d5c12df004e7a938dda1d4210036f9cb64474528e8e4e7da5947eaa2ebd6  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/lib.rs\n0aa1419b2299376086a19d2d8ee91d839fe5d18951516efac0466424b8951386  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/std_spec/mod.rs\nf11861e104c9c3c67201576445a9545e74680a378d9354b0860fab753172323e  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/src/std_spec/panicking.rs\n1614477f4e3d2eece552387762ebd843a991441ec329e65e54f8ed67d62443c1  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/tests/pass/true.rs\n0b81fe35af8d5a905704c30abcc3fef683fc898e2ae6f48c93c7eaa4f0dbb04f  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts/tests/test.rs\n82d66996c56a6e53cc3aeb88e59cda4991ff5dc68d980ccc29d3893fd22f4c99  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/Cargo.toml\n427d0b53f7447a3bfa7142d5d2a3b00ff08afb7292d772e0ab27edd923b54824  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/Prusti.toml\n5186712752c4af05309f265e979de64a32f4134e463f164d353c077bb807b7d9  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/README.md\ndbfb3e69f11386bc6a4c7e6a23aced3b70adc3ccc5aed3acec531696ae632301  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/common.rs\n849134b414dbcd6becf6de8e201c2e1843ef4aac2837ceae2fc3bce9774c2b0c  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/extern_spec_rewriter/common.rs\n021a5568fc4fa085f750e9d74b857062ddaf1b09b59377ad92d17c0162048d75  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/extern_spec_rewriter/foreign_mods.rs\n6ee59e4e326af2b3987c4d55d97ed27817f725e28508f23c19d1d01c67388102  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/extern_spec_rewriter/functions.rs\nd1290fcf65f1d14a28825187a7215b536bc559442009caf35e0b4ee4b6de9c88  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/extern_spec_rewriter/impls.rs\n3bf4074f7de485bf7e2eff4c3f3e57a6dbc639cf63e6e9f88d0e059eb71b1ab5  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/extern_spec_rewriter/mod.rs\n2ee35269feadfce47ba35e033a558c0b3fc19d96bab85de3da2cdde2cd7f4ed4  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/extern_spec_rewriter/mods.rs\n12ff37198075c91431b1e2133373d2ab14bec50212b1f415fb1d3cdd7d95541c  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/extern_spec_rewriter/traits.rs\n86e20b7d30d639560cc3578dd48a69d7c72a72e8e6a6be897d13918b813dfa75  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/lib.rs\neb58cab6b2ead00f6f2fdfcf74706c646ffd2f346d8b68dd10cb0e713c20872e  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/parse_closure_macro.rs\nbfb08c304c53426e00bc267731a77161eff02a2b2631a34e6ae4381c8b952d6b  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/parse_quote_spanned.rs\n42dc917f60d35a81072c2b7da1f23aa9b785a328a4c98f18d40f045507c73918  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/predicate.rs\nb9bbd535e14f315c2e4dac1c7813577bea4f8204ac9812144a34e97e452bba56  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/print_counterexample.rs\n4acc8b151c4e9b0fc81c95762037a9744b52733fd7ba5f2ec97faab8a232cef2  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/rewriter.rs\n985d28564c960d42857ca2d68d92838060bffcecea298def41edfac47a94f285  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/span_overrider.rs\n32c98bbbc2fc3f099db0e32316ec2b029d9521074b04cad372be276b035fbeb9  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/spec_attribute_kind.rs\ne11ed0da6d881a7d0b1b89364a16902d89c6ecb4b858daff8511ebeffc43bbc8  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/specifications/common.rs\n3bdd5b7a528ed04e5c97b143c7867352e673eb9c31017304b21b6806e3e2d6fb  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/specifications/mod.rs\n89d2e20b8bcad4db497416cd34d45e7b7dd8e6dc045037c90504a84d768359fc  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/specifications/preparser.rs\n45c16ccb49af9492966e5c66cf2cfa20f3d5d29d3950aaf50b7d5472fd007e8c  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/specifications/untyped.rs\n01290c6f159a1099154c697f67447ec2a40a96baa3061638f3a5290d8401ebc1  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/type_cond_specs/mod.rs\n7e5ec25afbdfb96de145b125f5865518729ea816071cdb06eba8b87731eed7c9  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/type_model/mod.rs\n73bddf453fce5242c6dad3a8f935504d4ecafd8c744c44dc1b227fe54538303a  /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs/src/user_provided_type_params.rs\n";
const PACKAGES: &str = include_str!("/home/sahasta/.local/state/autonomous-lanes/slot-work/edf-panini/replay-1833/scripts/charon/replay_emitted/../../../docs/evidence/1816/compiled-packages.tsv");
const GRAPH: &str = include_str!("/home/sahasta/.local/state/autonomous-lanes/slot-work/edf-panini/replay-1833/scripts/charon/replay_emitted/graph1816.rs");
const RECORDER: &str = include_str!("/home/sahasta/.local/state/autonomous-lanes/slot-work/edf-panini/replay-1833/scripts/charon/replay_emitted/rustc1816.rs");
const LOCK: &str = include_str!("/home/sahasta/.local/state/autonomous-lanes/slot-work/edf-panini/replay-1833/scripts/charon/replay_emitted/../../../docs/evidence/1816/capture-r2/identity/Cargo.lock");
const IDENTITY: &str =
    include_str!("/home/sahasta/.local/state/autonomous-lanes/slot-work/edf-panini/replay-1833/scripts/charon/replay_emitted/../../../docs/evidence/1813/owned-r2/fixtures/identity/src/lib.rs");
const NEGATION: &str =
    include_str!("/home/sahasta/.local/state/autonomous-lanes/slot-work/edf-panini/replay-1833/scripts/charon/replay_emitted/../../../docs/evidence/1813/owned-r2/fixtures/identity_negation/src/lib.rs");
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
    Ok(parent.join(path.file_name().ok_or("no output name")?))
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
