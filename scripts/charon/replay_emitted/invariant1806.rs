//! Diagnostic experiment only; no emitter or runtime source is modified.
use std::{env, fs, path::Path, process::Command};

const SCALAR: &str = r##"#![no_std]
use prusti_contracts::*;
#[ensures(n == 0 || *acc == 1)]
pub fn f(n: usize, acc: &mut u32) {
    let mut i = 0;
    while i < n {
        *acc = 1;
        i += 1;
        body_invariant!(i <= n && (i == 0 || *acc == 1));
    }
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn observable_state() {
        for n in [0, 1, 2, 17, 255] {
            for initial in [0, 7, u32::MAX] {
                let mut acc = initial;
                f(n, &mut acc);
                assert_eq!(acc, if n == 0 { initial } else { 1 });
            }
        }
    }
}
"##;
const SNAPSHOT: &str = "    let __entry_len = out.len(); // diagnostic snapshot #1806\n";
const ANNOTATION: &str = "    body_invariant!(true); // diagnostic annotation #1806\n";

fn replace_once(s: &str, from: &str, to: &str) -> String {
    assert_eq!(s.matches(from).count(), 1, "ambiguous edit: {from}");
    s.replacen(from, to, 1)
}

fn run(root: &Path, name: &str, mode: &str, prusti: bool) -> (i32, String) {
    let executable = if prusti {
        "/mnt/ssrhdd/tools/prusti/bin/cargo-prusti"
    } else {
        "cargo"
    };
    let mut cmd = Command::new(executable);
    if !prusti {
        cmd.arg(mode);
    }
    let output = cmd
        .args(["--offline", "--manifest-path"])
        .arg(root.join("fixtures").join(name).join("Cargo.toml"))
        .env("PRUSTI_CHECK_OVERFLOWS", "true")
        .env(
            "CARGO_TARGET_DIR",
            Path::new(&env::var("SCRATCH_ROOT").expect("SCRATCH_ROOT required")).join(format!(
                "{name}-{}",
                if prusti { "prusti" } else { "native" }
            )),
        )
        .output()
        .expect("launch cargo");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    fs::write(
        root.join(format!(
            "{name}.{}.log",
            if prusti { "prusti" } else { "native" }
        )),
        &text,
    )
    .unwrap();
    (output.status.code().unwrap_or(-1), text)
}

fn main() {
    let args: Vec<_> = env::args().collect();
    assert_eq!(args.len(), 3, "usage: runner scalar|full|length RUN_NAME");
    let stage = &args[1];
    let tag = &args[2];
    assert!(
        matches!(stage.as_str(), "scalar" | "full" | "length"),
        "unknown stage"
    );
    assert!(
        !tag.is_empty()
            && tag
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
    );
    let root = Path::new("docs/evidence/1806").join(tag);
    fs::create_dir(&root).expect("new evidence directory required");
    let fixtures = root.join("fixtures");
    fs::create_dir(&fixtures).unwrap();
    let cases: Vec<(&str, String, Option<i32>)> = match stage.as_str() {
        "scalar" => vec![
            ("positive", SCALAR.into(), Some(0)),
            (
                "negation",
                replace_once(
                    SCALAR,
                    "\n}\n#[cfg(test)]",
                    "\n    prusti_assert!(!(n == 0 || *acc == 1));\n}\n#[cfg(test)]",
                ),
                Some(101),
            ),
            (
                "assignment_mutant",
                replace_once(SCALAR, "        *acc = 1;", "        *acc = 2;"),
                Some(101),
            ),
            (
                "bound_only",
                replace_once(SCALAR, "i <= n && (i == 0 || *acc == 1)", "i <= n"),
                Some(101),
            ),
        ],
        "length" => {
            let base = fs::read_to_string("docs/evidence/1790/r2/source/src/lib.rs").unwrap();
            let snapshot = replace_once(
                &base,
                "    static __PSYNC_LOOP_SITE_2:",
                &format!("{SNAPSHOT}    static __PSYNC_LOOP_SITE_2:"),
            );
            assert_eq!(snapshot.replace(SNAPSHOT, ""), base);
            vec![
                ("length_old_head", base, None),
                ("length_snapshot_head", snapshot.clone(), None),
                ("length_snapshot_tail", snapshot, None),
            ]
        }
        "full" => {
            let base = fs::read_to_string("docs/evidence/1790/r2/source/src/lib.rs").unwrap();
            vec![
                ("full_baseline", base.clone(), Some(101)),
                ("full_annotated", base, None),
            ]
        }
        _ => panic!("unknown stage"),
    };
    let block = fs::read_to_string("docs/evidence/1790/r2/source/src/replay_block.rs").unwrap();
    for (name, source, _) in &cases {
        let dir = fixtures.join(name);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("Cargo.toml"), format!(r#"[package]
name = "inv1806_{name}"
version = "0.1.0"
edition = "2024"
[dependencies]
prusti-contracts = {{ path = "/mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts" }}
[workspace]
"#)).unwrap();
        fs::write(dir.join("src/lib.rs"), source).unwrap();
        if stage == "full" || stage == "length" {
            let annotation = match *name {
                "full_annotated" => ANNOTATION.to_owned(),
                "length_old_head" => "    body_invariant!(out.len() >= old(out.len())); // diagnostic annotation #1806\n".into(),
                "length_snapshot_head" | "length_snapshot_tail" => "    body_invariant!(out.len() >= __entry_len); // diagnostic annotation #1806\n".into(),
                _ => String::new(),
            };
            let annotated = if *name == "length_snapshot_tail" {
                replace_once(
                    &block,
                    "    out.push(value);\n",
                    &format!("    out.push(value);\n{annotation}"),
                )
            } else if !annotation.is_empty() {
                replace_once(
                    &block,
                    "for __psync_item in __psync_items {\n",
                    &format!("for __psync_item in __psync_items {{\n{annotation}"),
                )
            } else {
                block.clone()
            };
            let erased = if annotation.is_empty() {
                annotated.clone()
            } else {
                replace_once(&annotated, &annotation, "")
            };
            assert_eq!(erased, block, "annotation erasure changed source");
            fs::write(dir.join("src/replay_block.rs"), annotated).unwrap();
        }
    }
    let mut rows = String::from("fixture\tnative\tprusti\tverification_error\tinternal_error\n");
    let mut ok = true;
    for (name, _, expected) in &cases {
        // The assignment mutant must compile and fail the same observable-state test.
        let mode = if *name == "positive"
            || *name == "assignment_mutant"
            || stage == "full"
            || stage == "length"
        {
            "test"
        } else {
            "build"
        };
        let (native, native_log) = run(&root, name, mode, false);
        let (prusti, log) = run(&root, name, mode, true);
        let checked = log.contains(&format!("Checking inv1806_{name}"));
        let verification_error = log.contains("[Prusti: verification error]");
        let internal_error = log.contains("[Prusti: internal error]");
        let row = format!("{name}\t{native}\t{prusti}\t{verification_error}\t{internal_error}\n");
        print!("{row}");
        rows.push_str(&row);
        fs::write(root.join("summary.tsv"), &rows).unwrap();
        ok &= checked;
        ok &= if *name == "assignment_mutant" {
            native == 101 && native_log.contains("tests::observable_state ... FAILED")
        } else {
            native == 0
        };
        if let Some(expected) = expected {
            ok &= prusti == *expected;
            if *expected != 0 {
                ok &= if stage == "scalar" {
                    verification_error
                        && !internal_error
                        && match *name {
                            "negation" => log.contains("the asserted expression might not hold"),
                            "assignment_mutant" => log.contains(
                                "loop invariant might not hold in the first loop iteration",
                            ),
                            "bound_only" => log.contains("postcondition might not hold"),
                            _ => false,
                        }
                } else {
                    internal_error
                };
            }
        }
    }
    assert!(
        ok,
        "experiment failed its expected controls; inspect retained logs"
    );
    println!("INVARIANT1806 stage={stage} expectations=pass");
}
