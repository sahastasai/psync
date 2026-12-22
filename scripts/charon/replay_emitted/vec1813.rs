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
                let out = f(out, value);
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
        .env("PRUSTI_DUMP_VIPER_PROGRAM", "true")
        .env(
            "PRUSTI_LOG_DIR",
            root.canonicalize().unwrap().join(format!("{name}-viper")),
        )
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
    assert_eq!(args.len(), 2, "usage: vec1813 RUN_NAME");
    let tag = &args[1];
    assert!(
        !tag.is_empty()
            && tag
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
    );
    let scratch = std::path::PathBuf::from(env::var("SCRATCH_ROOT").expect("SCRATCH_ROOT"));
    assert!(scratch.is_absolute(), "absolute scratch required");
    fs::create_dir(&scratch).expect("fresh scratch directory required");
    let root = Path::new("docs/evidence/1813").join(tag);
    fs::create_dir(&root).expect("fresh evidence directory required");
    let push = format!(
        "{PRELUDE}#[ensures(result.len() >= old(out.len()))]\npub fn f(mut out: Vec<u32>, value: u32) -> Vec<u32> {{\n    out.push(value);\n    out\n}}\n{TESTS}"
    );
    let identity = replace(
        &replace(&push, "    out.push(value);", "    let _ = value;"),
        "                expected.push(value);",
        "                let _ = value;",
    );
    let cases = [
        ("identity", identity.clone()),
        (
            "identity_negation",
            replace(
                &identity,
                "\n    let _ = value;",
                "\n    let entry = out.len();\n    let _ = value;\n    prusti_assert!(out.len() < entry);",
            ),
        ),
        ("push_return", push.clone()),
        (
            "push_bound",
            replace(
                &push,
                "#[ensures",
                "#[requires(out.len() < usize::MAX)]\n#[ensures",
            ),
        ),
        (
            "push_snapshot",
            replace(
                &replace(&push, "#[ensures(result.len() >= old(out.len()))]\n", ""),
                "    out.push(value);",
                "    let entry = out.len();\n    out.push(value);\n    prusti_assert!(out.len() >= entry);",
            ),
        ),
        (
            "identity_snapshot",
            replace(
                &replace(
                    &identity,
                    "#[ensures(result.len() >= old(out.len()))]\n",
                    "",
                ),
                "\n    let _ = value;",
                "\n    let entry = out.len();\n    let _ = value;\n    prusti_assert!(out.len() >= entry);",
            ),
        ),
        (
            "reset",
            replace(&push, "    out.push(value);", "    out = Vec::new();"),
        ),
    ];
    let mut summary =
        "fixture\tnative\tprusti\tassertion\tpostcondition\tinternal\tinvalid\n".to_owned();
    let mut ok = true;
    for (name, source) in cases {
        let dir = root.join("fixtures").join(name);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("Cargo.toml"), format!(r#"[package]
name = "vec1813_{name}"
version = "0.1.0"
edition = "2024"
[dependencies]
prusti-contracts = {{ path = "/mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts" }}
[workspace]
"#)).unwrap();
        fs::write(dir.join("src/lib.rs"), source).unwrap();
        let (native, nlog) = run(&root, name, false);
        fs::copy(dir.join("Cargo.lock"), dir.join("Cargo.native.lock")).unwrap();
        let (formal, log) = run(&root, name, true);
        fs::copy(dir.join("Cargo.lock"), dir.join("Cargo.formal.lock")).unwrap();
        let assertion = log.contains("the asserted expression might not hold");
        let post = log.contains("postcondition might not hold");
        let internal = log.contains("[Prusti: internal error]");
        let invalid = log.contains("[Prusti: invalid specification]");
        let row =
            format!("{name}\t{native}\t{formal}\t{assertion}\t{post}\t{internal}\t{invalid}\n");
        print!("{row}");
        summary.push_str(&row);
        fs::write(root.join("summary.tsv"), &summary).unwrap();
        ok &= log.contains(&format!("Checking vec1813_{name}"));
        ok &= !internal && !invalid;
        ok &= if name == "reset" {
            native == 101 && nlog.contains("length decreased")
        } else {
            native == 0 && nlog.contains("test result: ok. 1 passed")
        };
        ok &= match name {
            "identity" | "identity_snapshot" => formal == 0,
            "identity_negation" => formal == 101 && assertion,
            _ => formal == 0 || (formal == 101 && (assertion || post)),
        };
    }
    assert!(ok, "diagnostic receipts failed; inspect logs");
    println!("VEC1813 diagnostic receipts pass; push results require interpretation and controls");
}
