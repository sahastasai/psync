//! One-factor diagnostics; leaves emitter/runtime/captured sources unchanged.
use std::{env, fs, path::Path, process::Command};

const PRELUDE: &str =
    "#![no_std]\nuse prusti_contracts::*;\nextern crate alloc;\nuse alloc::vec::Vec;\n";
const TESTS: &str = r#"
#[cfg(test)] mod tests {
    use super::*;
    use alloc::vec;
    #[test] fn observable_state() {
        for initial in [vec![44], vec![], vec![44, 45, 46]] {
            for value in [0, 1, u32::MAX] {
                let mut out = Vec::with_capacity(initial.len() + 4);
                out.extend_from_slice(&initial);
                let mut expected = initial.clone();
                expected.push(value);
                f(&mut out, value);
                assert!(out.len() >= initial.len(), "length decreased");
                assert_eq!(out, expected);
            }
        }
    }
}
"#;

fn replace(s: &str, from: &str, to: &str) -> String {
    assert_eq!(s.matches(from).count(), 1, "ambiguous edit");
    s.replacen(from, to, 1)
}

fn run(root: &Path, name: &str, formal: bool) -> (i32, String) {
    let mut cmd = Command::new(if formal {
        "/mnt/ssrhdd/tools/prusti/bin/cargo-prusti"
    } else {
        "cargo"
    });
    if !formal {
        cmd.args(["test", "--offline"]);
    }
    let output = cmd
        .arg("--manifest-path")
        .arg(root.join("fixtures").join(name).join("Cargo.toml"))
        .env("PRUSTI_CHECK_OVERFLOWS", "true")
        .env("CARGO_HTTP_TIMEOUT", "30")
        .env("CARGO_NET_RETRY", "1")
        .env(
            "CARGO_TARGET_DIR",
            Path::new(&env::var("SCRATCH_ROOT").expect("SCRATCH_ROOT")).join(format!(
                "{name}-{}",
                if formal { "prusti" } else { "native" }
            )),
        )
        .output()
        .expect("launch cargo");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let code = output.status.code().unwrap_or(-1);
    let kind = if formal { "prusti" } else { "native" };
    fs::write(root.join(format!("{name}.{kind}.log")), &text).unwrap();
    fs::write(
        root.join(format!("{name}.{kind}.exit")),
        format!("{code}\n"),
    )
    .unwrap();
    (code, text)
}

fn main() {
    let args: Vec<_> = env::args().collect();
    assert_eq!(args.len(), 3, "usage: vec1808 plain|boundary RUN_NAME");
    let stage = &args[1];
    let tag = &args[2];
    assert!(
        matches!(stage.as_str(), "plain" | "boundary"),
        "unknown stage"
    );
    assert!(
        !tag.is_empty()
            && tag
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
    );
    let root = Path::new("docs/evidence/1808").join(tag);
    fs::create_dir(&root).expect("fresh evidence directory required");
    let positive = format!(
        "{PRELUDE}#[requires(out.len() < out.capacity())]\n#[ensures(out.len() >= old(out.len()))]\npub fn f(out: &mut Vec<u32>, value: u32) {{\n    out.push(value);\n}}\n{TESTS}"
    );
    let cases = if stage == "plain" {
        vec![
            (
                "push_unconstrained",
                replace(&positive, "#[requires(out.len() < out.capacity())]\n", ""),
            ),
            ("push_room", positive.clone()),
            (
                "push_exact",
                replace(
                    &positive,
                    "out.len() >= old(out.len())",
                    "out.len() == old(out.len()) + 1",
                ),
            ),
            (
                "push_negation",
                replace(
                    &positive,
                    "    out.push(value);",
                    "    let entry = out.len();\n    out.push(value);\n    prusti_assert!(out.len() < entry);",
                ),
            ),
            (
                "push_reset",
                replace(&positive, "    out.push(value);", "    *out = Vec::new();"),
            ),
        ]
    } else {
        let push = replace(&positive, "#[requires(out.len() < out.capacity())]\n", "");
        let identity = replace(
            &replace(&push, "    out.push(value);", "    let _ = value;"),
            "                expected.push(value);",
            "                let _ = value;",
        );
        vec![
            ("identity", identity.clone()),
            (
                "identity_negation",
                replace(
                    &identity,
                    "\n    let _ = value;\n}",
                    "\n    let entry = out.len();\n    let _ = value;\n    prusti_assert!(out.len() < entry);\n}",
                ),
            ),
            ("push_unconstrained", push.clone()),
            (
                "push_scalar_bound",
                replace(
                    &push,
                    "#[ensures",
                    "#[requires(out.len() < usize::MAX)]\n#[ensures",
                ),
            ),
            (
                "push_snapshot",
                replace(
                    &push,
                    "    out.push(value);",
                    "    let entry = out.len();\n    out.push(value);\n    prusti_assert!(out.len() >= entry);",
                ),
            ),
            (
                "push_reset",
                replace(&push, "    out.push(value);", "    *out = Vec::new();"),
            ),
        ]
    };
    for (name, source) in &cases {
        let dir = root.join("fixtures").join(name);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("Cargo.toml"), format!(r#"[package]
name = "vec1808_{name}"
version = "0.1.0"
edition = "2024"
[dependencies]
prusti-contracts = {{ path = "/mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts" }}
[workspace]
"#)).unwrap();
        fs::write(dir.join("src/lib.rs"), source).unwrap();
    }
    let mut summary = "fixture\tnative\tprusti\tverification_error\tinternal_error\n".to_owned();
    let mut ok = true;
    for (name, _) in cases {
        let (native, nlog) = run(&root, name, false);
        let (formal, log) = run(&root, name, true);
        let verr = log.contains("[Prusti: verification error]");
        let internal = log.contains("[Prusti: internal error]");
        let row = format!("{name}\t{native}\t{formal}\t{verr}\t{internal}\n");
        print!("{row}");
        summary.push_str(&row);
        fs::write(root.join("summary.tsv"), &summary).unwrap();
        ok &= log.contains(&format!("Checking vec1808_{name}"));
        ok &= if name == "push_reset" {
            native == 101
                && nlog.contains("tests::observable_state ... FAILED")
                && nlog.contains("length decreased")
        } else {
            native == 0 && nlog.contains("test result: ok. 1 passed")
        };
        // Exploration records formal failures without treating them as accepted proofs.
        ok &= formal == 0 || (formal == 101 && (verr || internal));
        if stage == "boundary" {
            let diagnostic = match name {
                "identity" => formal == 0 && !verr && !internal,
                "identity_negation" | "push_snapshot" => {
                    formal == 101 && log.contains("the asserted expression might not hold")
                }
                "push_unconstrained" | "push_scalar_bound" | "push_reset" => {
                    formal == 101 && log.contains("postcondition might not hold")
                }
                _ => false,
            };
            ok &= diagnostic && !internal && !log.contains("[Prusti: invalid specification]");
        }
    }
    assert!(ok, "diagnostic receipts failed; inspect logs");
    println!("VEC1808 stage={stage} diagnostic receipts pass (not a blanket Prusti pass)");
}
