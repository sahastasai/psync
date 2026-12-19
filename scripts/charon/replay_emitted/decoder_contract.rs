//! Materialize the exact decoder body with a semantic Prusti contract, without Vec or async.
use std::{env, fs, path::Path};

fn item(source: &str, start: &str, end: &str) -> String {
    assert_eq!(source.matches(start).count(), 1, "ambiguous source marker");
    let source = &source[source.find(start).unwrap()..];
    let end = source.find(end).unwrap() + end.len();
    source[..end].to_owned()
}

fn main() {
    let args: Vec<_> = env::args_os().collect();
    assert_eq!(args.len(), 3, "decoder_contract REPLAY_ROOT OUTPUT");
    let root = Path::new(&args[1]);
    let out = Path::new(&args[2]);
    let source = fs::read_to_string(root.join("src/lib.rs")).unwrap();
    let residual = item(&source, "pub struct ResultResidual<E>", ";");
    let alias = item(&source, "pub type Item =", ";");
    let enc = item(&source, "pub fn enc(", "\n}");
    let contract = fs::read_to_string(root.join("decoder_spec.rs")).unwrap();
    let lib = format!(
        "use prusti_contracts::*;\npub mod rt {{\n{residual}\npub type Payload = core::convert::Infallible;\n}}\n{alias}\n{contract}\n#[pure]\n#[ensures(encodes(o, &result))]\n{enc}\n"
    );
    fs::create_dir_all(out.join("src")).unwrap();
    fs::write(out.join("src/lib.rs"), lib).unwrap();
    fs::write(out.join("decoder-body.rs"), enc).unwrap();
    fs::write(out.join("Cargo.toml"), r#"[package]
name = "decoder_contract1737"
version = "0.1.0"
edition = "2024"
[dependencies]
prusti-contracts = { path = "/mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts" }
[features]
vacuity = []
[workspace]
"#).unwrap();
    println!("DECODER1737_MATERIALIZED enc=unchanged residual=unchanged alias=unchanged");
}
