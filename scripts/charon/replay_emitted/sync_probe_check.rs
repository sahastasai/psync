//! Backward compatibility and annotation-erasure checks for the diagnostic materializer.
use std::{fs, path::Path, process::Command};

fn run(command: &mut Command) {
    assert!(command.status().unwrap().success(), "{command:?}");
}

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    assert_eq!(args.len(), 3, "sync_probe_check REPO OUTPUT");
    let repo = Path::new(&args[1]);
    let output = Path::new(&args[2]);
    fs::create_dir_all(output).unwrap();
    let source = repo.join("scripts/charon/replay_emitted");
    let previous = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args([
            "show",
            "67e7b42fec549e0ab8849d08f78fcffb65e1396a:scripts/charon/replay_emitted/sync_probe.rs",
        ])
        .output()
        .unwrap();
    assert!(previous.status.success());
    fs::write(output.join("previous.rs"), previous.stdout).unwrap();
    for (name, input) in [
        ("previous", output.join("previous.rs")),
        ("current", source.join("sync_probe.rs")),
    ] {
        run(Command::new("rustc")
            .arg("--edition=2024")
            .arg(input)
            .arg("-o")
            .arg(output.join(name)));
        run(Command::new(output.join(name))
            .arg(&source)
            .arg(output.join(format!("{name}-plain"))));
    }
    run(Command::new(output.join("current"))
        .arg(&source)
        .arg(output.join("with-contracts"))
        .arg(source.join("prusti/src/lib.rs")));
    for file in [
        "Cargo.toml",
        "src/lib.rs",
        "src/replay_block.rs",
        "src/replay_block_mutant.rs",
    ] {
        assert_eq!(
            fs::read(output.join("previous-plain").join(file)).unwrap(),
            fs::read(output.join("current-plain").join(file)).unwrap(),
            "plain mode changed: {file}"
        );
    }
    let instrumented = fs::read_to_string(output.join("with-contracts/src/lib.rs")).unwrap();
    let erased = instrumented
        .strip_prefix("#![feature(allocator_api)]\n")
        .unwrap()
        .replace("extern crate std;\nmod std_contracts;\n", "");
    assert_eq!(
        erased,
        fs::read_to_string(output.join("current-plain/src/lib.rs")).unwrap()
    );
    for file in ["replay_block.rs", "replay_block_mutant.rs"] {
        assert_eq!(
            fs::read(source.join("src").join(file)).unwrap(),
            fs::read(output.join("with-contracts/src").join(file)).unwrap()
        );
    }
    println!("SYNC_PROBE_COMPAT_PASS files=4 annotation_erasure=exact replay_includes=2");
}
