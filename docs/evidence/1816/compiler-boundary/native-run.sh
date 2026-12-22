# Native (non-Prusti) cargo check of the capture-r1 identity fixture with the formal
# feature selection, every rustc process recorded by rustc1816 as RUSTC_WRAPPER.
# Usage: bash native-run.sh /abs/rustc1816 /abs/new-scratch TAG [online]
# (native-r1..r3: exact scripts kept in their dirs as run.sh)
set -u
bin=$1 s=$2 tag=$3 net=${4:-offline}
W=/home/sahasta/.local/state/autonomous-lanes/slot-work/edf-panini/graph-1816
E=$W/docs/evidence/1816/compiler-boundary/$tag F=$W/docs/evidence/1816/capture-r1/identity
test ! -e "$E" && test ! -e "$s" || { echo "fresh evidence and scratch required"; exit 1; }
mkdir -p "$E/capture" "$s/fixture/src" || exit 1
cp "$F/Cargo.toml" "$s/fixture/" && cp "$F/src/lib.rs" "$s/fixture/src/" || exit 1
export HOME=/home/sahasta PATH=/nix/store/90ljbla2hjxx5w372fcwsl82i5pvn771-rustup-1.29.0/bin:/etc/profiles/per-user/sahasta/bin:/run/current-system/sw/bin
export RUSTUP_TOOLCHAIN=nightly-2026-08-15 RUSTC_WRAPPER=$bin RUSTC1816_DIR=$E/capture
export CARGO_TARGET_DIR=$s/target PRUSTI_CHECK_OVERFLOWS=true CARGO_HTTP_TIMEOUT=30 CARGO_NET_RETRY=1
sha256sum -- "$bin" > "$E/wrapper.sha256" || exit 1
{ cargo --version; rustc -vV; } > "$E/toolchain.txt" 2>&1
cd "$s/fixture" || exit 1
# r1 showed evicted shared .crate archives: fetch (network) and offline check in one job.
[ "$tag" = native-r1 ] || { cargo fetch > "$E/fetch.stdout" 2> "$E/fetch.stderr"; echo $? > "$E/fetch.exit"; }
cargo check $([ "$net" = online ] || echo --offline) --features prusti-contracts/prusti > "$E/cargo.stdout" 2> "$E/cargo.stderr"
echo $? > "$E/cargo.exit"
cp Cargo.lock "$E/after.lock"
echo "cargo exit $(cat "$E/cargo.exit"); records $(ls "$E/capture" | wc -l)"
