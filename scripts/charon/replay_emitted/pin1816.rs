//! Restrict registry resolution to an explicit captured name/version set.
//! This snapshots dependencies; it does not establish source or verifier correctness.
use std::{env, fs, path::Path, process::Command};

fn log(root: &Path, name: &str, command: &mut Command) {
    fs::write(
        root.join(format!("{name}.command")),
        format!("{command:?}\n"),
    )
    .unwrap();
    let output = command.output().unwrap();
    fs::write(root.join(format!("{name}.stdout")), output.stdout).unwrap();
    fs::write(root.join(format!("{name}.stderr")), output.stderr).unwrap();
    fs::write(
        root.join(format!("{name}.exit")),
        format!("{}\n", output.status),
    )
    .unwrap();
    assert!(output.status.success(), "{name} failed; see retained logs");
}

fn main() {
    let args: Vec<_> = env::args().collect();
    assert_eq!(args.len(), 3, "pin1816 PACKAGES.tsv NEW_ABSOLUTE_ROOT");
    let root = Path::new(&args[2]);
    assert!(root.is_absolute(), "absolute output required");
    // create_dir refuses an existing directory before writing anything inside it.
    fs::create_dir(root).unwrap();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/lib.rs"), "").unwrap();
    let rows = fs::read_to_string(&args[1]).unwrap();
    let mut manifest = String::from(
        "[package]\nname = \"graph1816_pin\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[workspace]\n[dependencies]\n",
    );
    let mut expected = String::new();
    for line in rows.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        assert_eq!(fields.len(), 4, "metadata row needs four fields");
        if fields[2] != "registry+https://github.com/rust-lang/crates.io-index" {
            continue;
        }
        let (name, version) = (fields[0], fields[1]);
        assert!(!name.is_empty() && !version.is_empty());
        assert!(
            name.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        );
        assert!(
            version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
        );
        manifest.push_str(&format!(
            "{name} = {{ version = \"={version}\", default-features = false }}\n"
        ));
        expected.push_str(&format!("{name}\t{version}\n"));
    }
    assert!(!expected.is_empty(), "empty registry snapshot");
    fs::write(root.join("Cargo.toml"), manifest).unwrap();
    fs::write(root.join("expected-registry.tsv"), expected).unwrap();
    log(
        root,
        "vendor",
        Command::new("cargo")
            .args(["vendor", "--versioned-dirs", "--manifest-path"])
            .arg(root.join("Cargo.toml"))
            .arg(root.join("vendor")),
    );
    fs::create_dir(root.join("cargo-home")).unwrap();
    fs::copy(
        root.join("vendor.stdout"),
        root.join("cargo-home/config.toml"),
    )
    .unwrap();
    println!(
        "snapshot prepared at {}; inspect vendor/config and independently compare versions",
        root.display()
    );
}
