//! Independent Cargo flag transport control for the scoped #1837 replay review.
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    let root = PathBuf::from(env::args_os().nth(1).expect("fresh absolute scratch"));
    assert!(root.is_absolute());
    fs::create_dir(&root).unwrap();
    fs::create_dir(root.join("src")).unwrap();
    fs::create_dir(root.join("cargo-home")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"env1837\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[workspace]\n",
    )
    .unwrap();
    fs::write(
        root.join("src/lib.rs"),
        "#![allow(unexpected_cfgs)]\n#[cfg(panini1837_foreign)]\ncompile_error!(\"foreign flags reached Cargo\");\npub fn identity(x: u32) -> u32 { x }\n",
    )
    .unwrap();
    for (name, explicit, expected) in [
        ("clean", false, 0),
        ("inherited", false, 0),
        ("explicit", true, 101),
    ] {
        let mut cmd = Command::new("trs");
        cmd.args([
            "run",
            "--name",
            "panini1837-env-cargo",
            "--class",
            "interactive",
            "--mem",
            "512M",
            "--cpus",
            "1",
            "--timeout",
            "3",
            "--dir",
        ])
        .arg(&root)
        .arg("--env")
        .arg(format!("CARGO_HOME={}", root.join("cargo-home").display()))
        .arg("--env")
        .arg(format!("CARGO_TARGET_DIR={}", root.join(name).display()))
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS");
        if name != "clean" {
            cmd.env("RUSTFLAGS", "--cfg=panini1837_foreign");
        }
        if explicit {
            cmd.args(["--env", "RUSTFLAGS=--cfg=panini1837_foreign"]);
        }
        cmd.args([
            "--",
            "/nix/store/90ljbla2hjxx5w372fcwsl82i5pvn771-rustup-1.29.0/bin/rustup",
            "run",
            "nightly-2026-08-15",
            "cargo",
            "check",
            "--offline",
        ]);
        fs::write(root.join(format!("{name}.command")), format!("{cmd:?}\n")).unwrap();
        let result = cmd.output().unwrap();
        fs::write(root.join(format!("{name}.stdout")), &result.stdout).unwrap();
        fs::write(root.join(format!("{name}.stderr")), &result.stderr).unwrap();
        let code = result.status.code().expect("non-signal trs status");
        fs::write(root.join(format!("{name}.exit")), format!("{code}\n")).unwrap();
        assert_eq!(code, expected, "{name}: inspect retained output");
        if explicit {
            assert!(
                String::from_utf8_lossy(&result.stdout).contains("foreign flags reached Cargo")
            );
        }
        println!("{name}: {code} (expected {expected})");
    }
    println!(
        "PASS current trs transport: inherited flag has no observed effect; explicit flag reaches Cargo"
    );
}
