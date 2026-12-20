//! Materialize the synchronous experiment without its async prefix test boundary.
//! The emitted replay and copied runtime definitions remain byte-for-byte unchanged.
use std::{fs, path::Path};
fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    assert!(
        args.len() == 3 || args.len() == 4,
        "sync_probe ROOT OUTPUT [VEC_CONTRACT_SOURCE]"
    );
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
    let contracts = args.get(3).map(|path| {
        let source = fs::read_to_string(path).unwrap();
        let boundary = "#[requires(out.len() < usize::MAX)]";
        assert_eq!(source.matches(boundary).count(), 2);
        let source = &source[..source.find(boundary).unwrap()];
        fs::write(out.join("src/std_contracts.rs"), source).unwrap();
        sync = sync.replace(
            "extern crate alloc;",
            "extern crate alloc;\nextern crate std;\nmod std_contracts;",
        );
        sync.insert_str(0, "#![feature(allocator_api)]\n");
    });
    fs::write(out.join("src/lib.rs"), sync).unwrap();
    for file in ["replay_block.rs", "replay_block_mutant.rs"] {
        fs::copy(root.join("src").join(file), out.join("src").join(file)).unwrap();
    }
    let mut manifest = "[package]\nname = \"replay_sync1737\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[lib]\npath = \"src/lib.rs\"\n[workspace]\n".to_owned();
    if contracts.is_some() {
        manifest.push_str("[dependencies]\nprusti-contracts = { path = \"/mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts\" }\n[features]\nnext-probe = []\n");
    }
    fs::write(out.join("Cargo.toml"), manifest).unwrap();
    println!("SYNC1737_MATERIALIZED removed=emitted_prefix replay=unchanged");
}
