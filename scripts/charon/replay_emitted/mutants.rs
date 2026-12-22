//! Compile source mutants in scratch copies; an ill-typed mutant cannot count as a rejection.
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(cmd: &mut Command, log: &Path) -> Output {
    let out = cmd.output().expect("run compiler/test");
    let mut text = out.stdout.clone();
    text.extend(&out.stderr);
    fs::write(log, text).unwrap();
    out
}
fn build(root: &Path, dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let lib = dir.join("libreplay_emitted.rlib");
    assert!(
        run(
            Command::new("rustc")
                .args([
                    "--edition=2024",
                    "--crate-name=replay_emitted",
                    "--crate-type=rlib"
                ])
                .arg(dir.join("src/lib.rs"))
                .arg("-o")
                .arg(&lib),
            &dir.join("build.log")
        )
        .status
        .success(),
        "mutant must compile: {}",
        dir.display()
    );
    let state = dir.join("state");
    assert!(
        run(
            Command::new("rustc")
                .args(["--edition=2024", "--test"])
                .arg(root.join("tests/state.rs"))
                .arg("--extern")
                .arg(format!("replay_emitted={}", lib.display()))
                .arg("-o")
                .arg(&state),
            &dir.join("state-build.log")
        )
        .status
        .success()
    );
    let old = dir.join("legacy");
    assert!(
        run(
            Command::new("rustc")
                .args(["--edition=2024", "--test"])
                .arg(dir.join("src/lib.rs"))
                .arg("-o")
                .arg(&old),
            &dir.join("legacy-build.log")
        )
        .status
        .success()
    );
    (state, old)
}
fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    assert_eq!(args.len(), 3, "mutants ROOT SCRATCH");
    let root = Path::new(&args[1]);
    let scratch = Path::new(&args[2]);
    // Two state-only mutants leave the legacy return-only tests green.
    let cases = [
        ("baseline", "replay_block.rs", "", "", true),
        (
            "error-write",
            "replay_block.rs",
            "rt::exit_at::<2, 0>();",
            "out.push(0); rt::exit_at::<2, 0>();",
            true,
        ),
        (
            "error-clear",
            "replay_block.rs",
            "rt::exit_at::<2, 0>();",
            "out.clear(); rt::exit_at::<2, 0>();",
            true,
        ),
        (
            "reverse",
            "replay_block.rs",
            "in __psync_items {",
            "in __psync_items.into_iter().rev() {",
            false,
        ),
        (
            "drop-rest",
            "replay_block.rs",
            "out.push(value);",
            "let _ = value;",
            false,
        ),
        (
            "wrong-error",
            "prefix_closure.rs",
            "Option::Some(r);",
            "Option::Some(rt::ResultResidual(0));",
            true,
        ),
        (
            "wrong-value",
            "prefix_closure.rs",
            "Option::Some((value,))",
            "Option::Some((0,))",
            true,
        ),
    ];
    for (name, file, from, to, legacy_ok) in cases {
        let dir = scratch.join(name);
        fs::create_dir_all(dir.join("src")).unwrap();
        for f in [
            "lib.rs",
            "replay_block.rs",
            "replay_block_mutant.rs",
            "prefix_closure.rs",
        ] {
            let text = fs::read_to_string(root.join("src").join(f)).unwrap();
            let text = if f == file && !from.is_empty() {
                assert_eq!(text.matches(from).count(), 1);
                text.replacen(from, to, 1)
            } else {
                text
            };
            fs::write(dir.join("src").join(f), text).unwrap();
        }
        let (state, legacy) = build(root, &dir);
        let s = run(&mut Command::new(&state), &dir.join("state.log"));
        let l = run(&mut Command::new(&legacy), &dir.join("legacy.log"));
        assert_eq!(l.status.success(), legacy_ok, "legacy expectation: {name}");
        if name == "baseline" {
            assert!(s.status.success());
        } else {
            assert_eq!(
                s.status.code(),
                Some(101),
                "state assertion failure: {name}"
            );
            let log = String::from_utf8_lossy(&s.stdout);
            for test in [
                "exhaustive_state_contract",
                "source_decoder_covers_distinct_repeated_and_two_errors",
                "state_survives_first_error_and_rest_stops",
            ] {
                assert!(
                    log.contains(&format!("test {test} ... FAILED")),
                    "intended state obligation: {name}: {test}"
                );
            }
        }
        println!(
            "{name}: compiled, legacy={}, state={}",
            l.status.code().unwrap(),
            s.status.code().unwrap()
        );
    }
    println!("STATE_MUTANTS1737_PASS baseline=1 rejected=6 legacy_blind=4");
}
