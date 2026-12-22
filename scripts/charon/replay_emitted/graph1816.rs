//! Observe the supported Cargo process boundary; never change installed tools.
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const WRAPPER: &str = "/mnt/ssrhdd/tools/prusti/bin/cargo-prusti";
const CONTRACTS: &str = "/mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts";

fn write_new(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap();
    file.write_all(bytes.as_ref()).unwrap();
}
fn snapshot(from: &Path, to: &Path) {
    if from.exists() {
        write_new(to, fs::read(from).unwrap());
    }
}
fn log_command(dir: &Path, cmd: &mut Command, name: &str) -> i32 {
    write_new(dir.join(format!("{name}.command")), format!("{cmd:?}\n"));
    let output = cmd.output().unwrap();
    write_new(dir.join(format!("{name}.stdout")), &output.stdout);
    write_new(dir.join(format!("{name}.stderr")), &output.stderr);
    let code = output.status.code().unwrap_or(-1);
    write_new(dir.join(format!("{name}.exit")), format!("{code}\n"));
    code
}
fn proxy(args: &[String]) -> ! {
    let root = PathBuf::from(env::var_os("GRAPH_CAPTURE").unwrap());
    let manifest = PathBuf::from(env::var_os("GRAPH_MANIFEST").unwrap());
    let dir = root.join(format!("{}-{}", args.first().unwrap(), std::process::id()));
    fs::create_dir(&dir).unwrap();
    write_new(
        dir.join("args.txt"),
        args.iter().map(|x| format!("{x}\n")).collect::<String>(),
    );
    let mut context = String::new();
    for key in [
        "RUSTUP_TOOLCHAIN",
        "RUSTC",
        "CARGO_TARGET_DIR",
        "PRUSTI_CARGO",
        "PRUSTI_CHECK_OVERFLOWS",
        "CARGO_NET_OFFLINE",
    ] {
        context.push_str(&format!("{key}={:?}\n", env::var_os(key)));
    }
    write_new(dir.join("context.txt"), context);
    snapshot(&manifest, &dir.join("before.toml"));
    snapshot(
        &manifest.with_file_name("Cargo.lock"),
        &dir.join("before.lock"),
    );
    let status = Command::new("cargo").args(args).status().unwrap();
    snapshot(&manifest, &dir.join("after.toml"));
    snapshot(
        &manifest.with_file_name("Cargo.lock"),
        &dir.join("after.lock"),
    );
    let code = status.code().unwrap_or(-1);
    write_new(dir.join("exit.txt"), format!("{code}\n"));
    std::process::exit(code);
}
fn tag_ok(tag: &str) -> bool {
    !tag.is_empty()
        && tag
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
}
fn run(tag: &str, offline: bool) {
    assert!(tag_ok(tag), "unsafe tag");
    let scratch = PathBuf::from(env::var_os("SCRATCH_ROOT").expect("SCRATCH_ROOT"));
    assert!(scratch.is_absolute(), "absolute scratch required");
    let root = Path::new("docs/evidence/1816").join(tag);
    assert!(
        !root.exists() && !scratch.exists(),
        "fresh evidence and scratch required"
    );
    fs::create_dir(&root).unwrap();
    fs::create_dir(&scratch).unwrap();
    let root = root.canonicalize().unwrap();
    let exe = env::current_exe().unwrap();
    let mut summary =
        String::from("fixture\tformal_exit\tassertion\tpostcondition\tinternal\tinvalid\n");
    for name in if offline {
        vec!["identity", "identity_negation"]
    } else {
        vec!["identity"]
    } {
        let dir = root.join(name);
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("src")).unwrap();
        fs::create_dir(dir.join("capture")).unwrap();
        let old = Path::new("docs/evidence/1813/owned-r2/fixtures").join(name);
        write_new(
            dir.join("src/lib.rs"),
            fs::read(old.join("src/lib.rs")).unwrap(),
        );
        write_new(
            dir.join("Cargo.toml"),
            format!(
                "[package]\nname = \"vec1813_identity\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\nprusti-contracts = {{ path = \"{CONTRACTS}\" }}\n[workspace]\n"
            ),
        );
        if offline {
            let seed = PathBuf::from(env::var_os("GRAPH_SEED_LOCK").expect("GRAPH_SEED_LOCK"));
            write_new(dir.join("Cargo.lock"), fs::read(seed).unwrap());
        }
        let mut command = Command::new(WRAPPER);
        command
            .arg("--manifest-path")
            .arg(dir.join("Cargo.toml"))
            .env("PRUSTI_CARGO_PATH", &exe)
            .env("GRAPH_CAPTURE", dir.join("capture"))
            .env("GRAPH_MANIFEST", dir.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", scratch.join(name))
            .env("PRUSTI_CHECK_OVERFLOWS", "true")
            .env("CARGO_HTTP_TIMEOUT", "30")
            .env("CARGO_NET_RETRY", "1");
        if offline {
            command
                .args(["--offline", "--locked"])
                .env("CARGO_NET_OFFLINE", "true");
        }
        let code = log_command(&dir, &mut command, "formal");
        let log = fs::read_to_string(dir.join("formal.stderr")).unwrap();
        let assertion = log.contains("the asserted expression might not hold");
        let post = log.contains("postcondition might not hold");
        let internal = log.contains("[Prusti: internal error]");
        let invalid = log.contains("[Prusti: invalid specification]");
        summary.push_str(&format!(
            "{name}\t{code}\t{assertion}\t{post}\t{internal}\t{invalid}\n"
        ));
        fs::write(root.join("summary.tsv"), &summary).unwrap();
        println!("{name}: {code}, assertion={assertion}, internal={internal}");
        assert!(!internal && !invalid && !post, "wrong diagnostic");
        assert!(
            log.contains("Checking vec1813_identity"),
            "checker not reached"
        );
        assert!(
            if name == "identity" {
                code == 0 && !assertion
            } else {
                code == 101 && assertion
            },
            "unexpected formal result"
        );
    }
    println!("GRAPH1816 expected diagnostic results; dependency audit still required");
}
fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    if env::var_os("GRAPH_CAPTURE").is_some() {
        proxy(&args);
    }
    match args.as_slice() {
        [mode, tag] if mode == "capture" || mode == "offline" => run(tag, mode == "offline"),
        _ => panic!("usage: graph1816 capture|offline TAG"),
    }
}
