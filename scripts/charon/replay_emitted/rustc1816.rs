//! Cargo `RUSTC_WRAPPER` for #1816: record one compiler process boundary
//! (exact argv bytes, cwd, Cargo package env, compiler and `--extern` input
//! hashes taken before the compiler starts), then run the compiler with the same
//! arguments and inherited stdio, and exit with its status.
//!
//! Limits: hashes are observations at spawn time, not proof of what the compiler
//! later loaded; a compiler named without `/` is resolved through `PATH` (for
//! rustup that is the proxy, not the toolchain rustc); a signal death exits
//! 128+signal. If recording fails the wrapper panics and writes no `exit.txt`.
use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    io::Write,
    os::unix::{ffi::OsStrExt, process::ExitStatusExt},
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

const ENV: [&str; 6] = [
    "CARGO_PKG_NAME",
    "CARGO_PKG_VERSION",
    "CARGO_CRATE_NAME",
    "CARGO_PRIMARY_PACKAGE",
    "RUSTUP_TOOLCHAIN",
    "PRUSTI_CHECK_OVERFLOWS",
];

fn write_new(path: PathBuf, bytes: &[u8]) {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(bytes))
        .unwrap();
}

fn resolve(compiler: &OsStr) -> PathBuf {
    let path = Path::new(compiler);
    if compiler.as_bytes().contains(&b'/') {
        return path.into();
    }
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join(path))
        .find(|p| p.is_file())
        .expect("compiler not on PATH")
}

/// `--extern NAME=PATH` and `--extern=NAME=PATH` paths; `--extern NAME` has none.
fn externs(args: &[OsString]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for (i, arg) in args.iter().enumerate() {
        let value = match arg.as_bytes() {
            b"--extern" => args.get(i + 1).map(|v| v.as_bytes()),
            a => a.strip_prefix(b"--extern="),
        };
        if let Some(pos) = value.and_then(|v| v.iter().position(|&c| c == b'=')) {
            out.push(Path::new(OsStr::from_bytes(&value.unwrap()[pos + 1..])).into());
        }
    }
    out
}

fn main() {
    let argv: Vec<OsString> = env::args_os().skip(1).collect();
    let (compiler, args) = argv
        .split_first()
        .expect("usage: rustc1816 COMPILER ARGS...");
    let root = PathBuf::from(env::var_os("RUSTC1816_DIR").expect("RUSTC1816_DIR"));
    let nanos = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let dir = root.join(format!("{nanos}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();

    let mut bytes = Vec::new();
    for a in &argv {
        bytes.extend_from_slice(a.as_bytes());
        bytes.push(0);
    }
    write_new(dir.join("argv.bin"), &bytes);
    write_new(
        dir.join("cwd.txt"),
        env::current_dir().unwrap().as_os_str().as_bytes(),
    );
    let context: String = ENV
        .iter()
        .map(|k| format!("{k}={:?}\n", env::var_os(k)))
        .collect();
    write_new(dir.join("env.txt"), context.as_bytes());

    let mut inputs = vec![resolve(compiler)];
    inputs.extend(externs(args));
    let hashes = Command::new("sha256sum")
        .arg("--")
        .args(&inputs)
        .output()
        .unwrap();
    assert!(hashes.status.success(), "sha256sum failed");
    write_new(dir.join("inputs.sha256"), &hashes.stdout);

    let status = Command::new(compiler).args(args).status().unwrap();
    let (text, code) = match (status.code(), status.signal()) {
        (Some(c), _) => (format!("{c}\n"), c),
        (None, Some(s)) => (format!("signal {s}\n"), 128 + s),
        _ => unreachable!("status has neither code nor signal"),
    };
    write_new(dir.join("exit.txt"), text.as_bytes());
    std::process::exit(code);
}
