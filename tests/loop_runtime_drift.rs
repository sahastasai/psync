//! Freshness guard for hand-read inputs; this does not prove Rust/Lean equivalence.
use std::{fs, path::Path, process::Command};

const MANIFEST: &str = include_str!("../verify/loop-runtime.sha256");
const PROOF_MAP: &str = include_str!("../docs/research/loops-proof-map.md");
/// `LoopImpure.lean` is a counterexample, not a model of the runtime.
const EXEMPT: &[&str] = &["LoopImpure.lean"];

/// §5 runtime-bridge model files missing from `manifest`.
fn unpinned(map: &str, manifest: &str) -> Vec<String> {
    map.split("\n## ")
        .find(|s| s.starts_with("5. Runtime bridge"))
        .expect("proof map §5")
        .lines()
        .filter_map(|l| l.strip_prefix("| `")?.split_once('`').map(|(f, _)| f))
        .filter(|f| !EXEMPT.contains(f) && !manifest.contains(&format!("  verify/{f}\n")))
        .map(String::from)
        .collect()
}

#[test]
fn every_runtime_bridge_model_is_pinned() {
    assert_eq!(unpinned(PROOF_MAP, MANIFEST), Vec::<String>::new());
    for line in MANIFEST.lines().filter(|l| l.contains("verify/")) {
        let dropped = MANIFEST.replacen(&format!("{line}\n"), "", 1);
        assert_eq!(
            unpinned(PROOF_MAP, &dropped).len(),
            1,
            "accepted unpinned: {line}"
        );
    }
}

fn check(root: &Path) -> bool {
    Command::new("sha256sum")
        .args(["--check", "--strict", "verify/loop-runtime.sha256"])
        .current_dir(root)
        .output()
        .expect("sha256sum is required for the runtime/model freshness gate")
        .status
        .success()
}

#[test]
fn reviewed_runtime_model_inputs_are_unchanged() {
    assert!(
        check(Path::new(env!("CARGO_MANIFEST_DIR"))),
        "runtime/model inputs drifted: review docs/research/loop-runtime-boundary.md before repinning"
    );
}

#[test]
fn rejects_runtime_and_model_drift_and_missing_inputs() {
    let root = std::env::temp_dir().join(format!("psync-runtime-drift-{}", std::process::id()));
    fs::create_dir(&root).expect("fresh fixture directory");
    fs::create_dir(root.join("verify")).unwrap();
    fs::write(root.join("verify/loop-runtime.sha256"), MANIFEST).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR"));
    for line in MANIFEST.lines() {
        let (_, name) = line.split_once("  ").expect("sha256sum manifest format");
        let target = root.join(name);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::copy(source.join(name), target).unwrap();
    }
    assert!(check(&root), "fixture control must pass");
    for (name, from, to) in [
        (
            "psync-graph/src/loops/mod.rs",
            "for __psync_item in __psync_items",
            "for __psync_item in __psync_items.into_iter().rev()",
        ),
        (
            "psync-graph/src/loops/mod.rs",
            "#(#reraise)*",
            "/* residual replay removed */",
        ),
        (
            "psync-graph/src/schedule.rs",
            "pub fn binding_pattern(&self) -> TokenStream",
            "pub fn wrong_binding_pattern(&self) -> TokenStream",
        ),
        (
            "psync-graph/src/exits.rs",
            "pub fn reraise(&self, krate: &TokenStream",
            "pub fn wrong_reraise(&self, krate: &TokenStream",
        ),
        (
            "src/graph_rt.rs",
            "this.results[slot.index] = Some(done);",
            "this.results[0] = Some(done);",
        ),
        ("src/graph_rt.rs", "slot.index = index;", "slot.index = 0;"),
        ("verify/LoopPoll.lean", "r.consumed + 1", "r.consumed + 2"),
        (
            "verify/LoopSlotPool.lean",
            "sl.set s none, s :: fr",
            "sl.set s none, fr",
        ),
    ] {
        let path = root.join(name);
        let original = fs::read_to_string(&path).unwrap();
        assert!(original.contains(from), "mutant anchor missing: {from}");
        fs::write(&path, original.replacen(from, to, 1)).unwrap();
        assert!(!check(&root), "accepted drift in {name}: {from}");
        fs::write(path, original).unwrap();
    }
    fs::remove_file(root.join("verify/LoopSlots.lean")).unwrap();
    assert!(!check(&root), "accepted missing model input");
    fs::remove_dir_all(root).unwrap();
}
