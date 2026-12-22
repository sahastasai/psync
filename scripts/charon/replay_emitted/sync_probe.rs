//! Materialize the synchronous experiment without its async prefix test boundary.
//! The emitted replay and copied runtime definitions remain byte-for-byte unchanged.
use std::{fs, path::Path};
fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    assert_eq!(args.len(), 3, "sync_probe ROOT OUTPUT");
    let root = Path::new(&args[1]);
    let out = Path::new(&args[2]);
    fs::create_dir_all(out.join("src")).unwrap();
    let lib = fs::read_to_string(root.join("src/lib.rs")).unwrap();
    let marker = "pub async fn emitted_prefix(";
    assert_eq!(lib.matches(marker).count(), 1);
    let start = lib.find(marker).unwrap();
    let end = start + lib[start..].find("\n}\n").unwrap() + 3;
    let mut sync = lib[..start].to_owned();
    sync.push_str(&lib[end..]);
    assert!(!sync.contains("async "));
    fs::write(out.join("src/lib.rs"), sync).unwrap();
    for file in ["replay_block.rs", "replay_block_mutant.rs"] {
        fs::copy(root.join("src").join(file), out.join("src").join(file)).unwrap();
    }
    fs::write(out.join("Cargo.toml"), "[package]\nname = \"replay_sync1737\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[lib]\npath = \"src/lib.rs\"\n[workspace]\n").unwrap();
    println!("SYNC1737_MATERIALIZED removed=emitted_prefix replay=unchanged");
}
