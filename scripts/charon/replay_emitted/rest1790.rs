//! Source-bound, closed-case contracts. This probe never treats a compiler error as a proof.
use std::{env, fs, path::Path, process::Command};

const CASES: [(&str, &str, &str); 3] = [
    (
        "distinct",
        "Ok(1), Ok(2), Ok(3)",
        "out.len() == 4 && out[0] == 44 && out[1] == 1 && out[2] == 2 && out[3] == 3",
    ),
    (
        "repeated",
        "Ok(5), Ok(5), Ok(5)",
        "out.len() == 4 && out[0] == 44 && out[1] == 5 && out[2] == 5 && out[3] == 5",
    ),
    (
        "two_errors",
        "Ok(1), Err(91), Err(92)",
        "out.len() == 2 && out[0] == 44 && out[1] == 1",
    ),
];

fn prepare(root: &Path, dest: &Path) {
    let captured = root.join("docs/evidence/1737/state-20261217/sync-source/src");
    let source = fs::read_to_string(captured.join("lib.rs")).unwrap();
    let body = fs::read_to_string(captured.join("replay_block.rs")).unwrap();
    assert_eq!(
        body,
        fs::read_to_string(root.join("scripts/charon/replay_emitted/src/replay_block.rs")).unwrap()
    );
    let start = source.find("pub mod rt {").unwrap();
    let end = source.find("/// Decoder:").unwrap();
    let runtime = &source[start..end];
    for control in ["positive", "negative", "mutant"] {
        let dir = dest.join(control);
        fs::create_dir_all(dir.join("src")).unwrap();
        let mut lib = format!("use prusti_contracts::*;\n{runtime}\n");
        for (name, inputs, state) in CASES {
            let status = if name == "two_errors" {
                "Err(e) => *e == 91, _ => false"
            } else {
                "Ok(()) => true, _ => false"
            };
            let predicate = format!("(match r {{ {status} }}) && {state}");
            lib.push_str(&format!(
                r#"
#[pure]
pub fn expected_{name}(r: &Result<(), u32>, out: &Vec<u32>) -> bool {{ {predicate} }}

#[requires(out.len() == 1 && out[0] == 44)]
#[ensures({neg}expected_{name}(&result, out))]
pub fn {name}(out: &mut Vec<u32>) -> Result<(), u32> {{
    let __psync_items: Vec<Item> = vec![{items}];
    static __PSYNC_LOOP_SITE_2: rt::Site = rt::Site;
    include!("replay_block.rs");
    Ok(())
}}
"#,
                neg = if control == "negative" { "!" } else { "" },
                items = inputs
                    .split(", ")
                    .map(|s| if s.starts_with("Ok(") {
                        format!("Ok((None, Some(({},))))", &s[3..s.len() - 1])
                    } else {
                        format!(
                            "Ok((Some(rt::ResultResidual({})), None))",
                            &s[4..s.len() - 1]
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        lib.push_str("\n#[cfg(test)] mod tests { use super::*;\n");
        for (name, _, _) in CASES {
            lib.push_str(&format!("#[test] fn {name}_contract() {{ let mut out = vec![44]; let r = {name}(&mut out); assert!({neg}expected_{name}(&r, &out)); }}\n", neg=if control == "negative" { "!" } else { "" }));
        }
        lib.push_str("}\n");
        fs::write(dir.join("src/lib.rs"), lib).unwrap();
        let loop_body = if control == "mutant" {
            assert_eq!(body.matches("out.push(value);").count(), 1);
            body.replace("out.push(value);", "out.push(0);")
        } else {
            body.clone()
        };
        fs::write(dir.join("src/replay_block.rs"), loop_body).unwrap();
        fs::write(dir.join("Cargo.toml"), r#"[package]
name = "rest_contract1790"
version = "0.1.0"
edition = "2024"
[dependencies]
prusti-contracts = { path = "/mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts" }
[workspace]
"#).unwrap();
    }
    println!("REST1790_PREPARED runtime=unchanged loop=unchanged cases=3 controls=3");
}

fn run(dest: &Path, targets: &Path) {
    // Independent compilation and execution precede formal verification. Each control gets a target.
    for control in ["positive", "negative", "mutant"] {
        let dir = dest.join(control);
        let target = targets.join(format!("native-{control}"));
        let output = Command::new("cargo")
            .args(["test", "--manifest-path"])
            .arg(dir.join("Cargo.toml"))
            .args(["--no-run", "--offline"])
            .env("CARGO_TARGET_DIR", &target)
            .env("RUSTFLAGS", "-C overflow-checks=yes")
            .output()
            .unwrap();
        fs::write(dest.join(format!("{control}-compile.log")), &output.stdout).unwrap();
        fs::write(
            dest.join(format!("{control}-compile.stderr")),
            &output.stderr,
        )
        .unwrap();
        assert!(output.status.success(), "native {control} must compile");
        let output = Command::new("cargo")
            .args(["test", "--manifest-path"])
            .arg(dir.join("Cargo.toml"))
            .arg("--offline")
            .env("CARGO_TARGET_DIR", &target)
            .env("RUSTFLAGS", "-C overflow-checks=yes")
            .output()
            .unwrap();
        let log = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        fs::write(dest.join(format!("{control}-native.log")), &log).unwrap();
        fs::write(
            dest.join(format!("{control}-native.exit")),
            format!("{}\n", output.status.code().unwrap_or(-1)),
        )
        .unwrap();
        assert_eq!(
            output.status.success(),
            control == "positive",
            "native {control}"
        );
        assert!(log.contains(if control == "positive" {
            "3 passed; 0 failed"
        } else {
            "0 passed; 3 failed"
        }));
        println!(
            "REST1790_NATIVE {control}={}",
            output.status.code().unwrap_or(-1)
        );
    }
    for control in ["positive", "negative", "mutant"] {
        let output = Command::new("timeout")
            .args([
                "240",
                "/mnt/ssrhdd/tools/prusti/bin/cargo-prusti",
                "--manifest-path",
            ])
            .arg(dest.join(control).join("Cargo.toml"))
            .arg("--offline")
            .env(
                "CARGO_TARGET_DIR",
                targets.join(format!("prusti-{control}")),
            )
            .env("PRUSTI_CHECK_OVERFLOWS", "true")
            .output()
            .unwrap();
        let log = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let code = output.status.code().unwrap_or(-1);
        fs::write(dest.join(format!("{control}-prusti.log")), &log).unwrap();
        fs::write(
            dest.join(format!("{control}-prusti.exit")),
            format!("{code}\n"),
        )
        .unwrap();
        assert!(
            log.contains("Checking rest_contract1790"),
            "control was not processed"
        );
        println!("REST1790_PRUSTI {control}={code}");
    }
    println!("REST1790_PROBE_COMPLETE (inspect diagnostics; this is not a semantic gate)");
}

fn isolate(root: &Path, dest: &Path) {
    let captured = root.join("docs/evidence/1737/state-20261217/sync-source/src");
    let source = fs::read_to_string(captured.join("lib.rs")).unwrap();
    let source = &source[..source
        .find("/// The emitted replay, from carried state")
        .unwrap()];
    let source = source
        .replacen("#![no_std]", "#![no_std]\nuse prusti_contracts::*;", 1)
        .replacen(
            "pub fn replay_state(",
            "#[ensures(out.len() >= old(out.len()))]\npub fn replay_state(",
            1,
        );
    fs::create_dir_all(dest.join("src")).unwrap();
    let tests = r#"
#[cfg(test)] mod tests {
    use super::*;
    use alloc::vec;
    #[test] fn distinct() {
        let mut out = vec![44];
        assert_eq!(replay_state([Ok(1), Ok(2), Ok(3)].map(enc).into(), &mut out), Ok(()));
        assert_eq!(out, [44, 1, 2, 3]);
    }
    #[test] fn repeated() {
        let mut out = vec![44];
        assert_eq!(replay_state([Ok(5), Ok(5), Ok(5)].map(enc).into(), &mut out), Ok(()));
        assert_eq!(out, [44, 5, 5, 5]);
    }
    #[test] fn two_errors() {
        let mut out = vec![44];
        assert_eq!(replay_state([Ok(1), Err(91), Err(92)].map(enc).into(), &mut out), Err(91));
        assert_eq!(out, [44, 1]);
    }
}
"#;
    fs::write(dest.join("src/lib.rs"), source + tests).unwrap();
    fs::copy(
        captured.join("replay_block.rs"),
        dest.join("src/replay_block.rs"),
    )
    .unwrap();
    let manifest =
        fs::read_to_string(root.join("docs/evidence/1790/r1/positive/Cargo.toml")).unwrap();
    fs::write(
        dest.join("Cargo.toml"),
        manifest.replace("rest_contract1790", "rest_isolation1790"),
    )
    .unwrap();
    println!("REST1790_ISOLATED supplied_vecs=true indexing_in_spec=false loop=unchanged");
}

fn main() {
    let args: Vec<_> = env::args_os().collect();
    assert_eq!(
        args.len(),
        4,
        "rest1790 prepare ROOT OUTPUT | run OUTPUT TARGETS"
    );
    match args[1].to_str().unwrap() {
        "prepare" => prepare(Path::new(&args[2]), Path::new(&args[3])),
        "run" => run(Path::new(&args[2]), Path::new(&args[3])),
        "isolate" => isolate(Path::new(&args[2]), Path::new(&args[3])),
        _ => panic!("unknown action"),
    }
}
