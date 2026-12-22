# Independent acceptance procedure; run from repository root under trs.
set -euo pipefail
W=$PWD
P=/tmp/panini1816-pin-r1
R=/tmp/panini1816-restored-r2
E=$W/docs/evidence/1816/pin-r1
export PATH=/run/current-system/sw/bin:/etc/profiles/per-user/sahasta/bin:$PATH
export RUSTUP_TOOLCHAIN=nightly-2026-08-15
# Archive only the source set, with stable metadata. Never include targets/cache.
test ! -e "$R"
tar -C "$P" --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -cf - vendor | zstd -q -o "$E/vendor.tar.zst"
mkdir "$R"
tar -C "$R" -xf "$E/vendor.tar.zst"
mkdir "$R/cargo-home"
printf '[source.crates-io]\nreplace-with="vendored-sources"\n[source.vendored-sources]\ndirectory="%s/vendor"\n' "$R" > "$R/cargo-home/config.toml"
sha256sum "$E/vendor.tar.zst" > "$E/vendor-archive.sha256"
# Compare installed path sources and executables before/after the restored run.
source_hashes() {
  rg --files /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-contracts-proc-macros /mnt/ssrhdd/tools/prusti/prusti-dev/prusti-contracts/prusti-specs | sort | xargs -d '\n' sha256sum
}
tool_hashes() {
  sha256sum /mnt/ssrhdd/tools/prusti/bin/cargo-prusti /mnt/ssrhdd/tools/prusti/prusti-dev/target/release/{cargo-prusti,prusti-rustc,prusti-driver} /mnt/ssrhdd/tools/prusti/prusti-dev/viper_tools/z3/bin/z3
}
source_hashes > "$E/path-sources.before.sha256"
tool_hashes > "$E/tools.before.sha256"
export CARGO_HOME=$R/cargo-home CARGO_NET_OFFLINE=true
export GRAPH_SEED_LOCK=$W/docs/evidence/1816/capture-r2/identity/Cargo.lock
export SCRATCH_ROOT=/tmp/panini1816-formal-restored-r2
export RUSTC_WRAPPER=/tmp/panini1816-audit-r2/rustc1816
export RUSTC1816_DIR=$W/docs/evidence/1816/compiler-boundary/offline-r2/capture
mkdir -p "$RUSTC1816_DIR"
strace -f -s 4096 -e trace=execve -o "$E/execve.txt" /tmp/panini1816-graph-r2 offline offline-r2
source_hashes > "$E/path-sources.after.sha256"
tool_hashes > "$E/tools.after.sha256"
cmp "$E/path-sources.before.sha256" "$E/path-sources.after.sha256"
cmp "$E/tools.before.sha256" "$E/tools.after.sha256"
driver=$(readlink -f /mnt/ssrhdd/tools/prusti/prusti-dev/target/release/prusti-driver)
rg -F "execve(\"$driver\"" "$E/execve.txt" > "$E/driver-execs.txt"
rg -q '= 0' "$E/driver-execs.txt"
cat docs/evidence/1816/offline-r2/identity/formal.stderr docs/evidence/1816/offline-r2/identity_negation/formal.stderr > docs/evidence/1816/compiler-boundary/offline-r2/cargo.stderr
printf 'identity0;negation101\n' > docs/evidence/1816/compiler-boundary/offline-r2/cargo.exit
bash docs/evidence/1816/compiler-boundary/compare.sh offline-r2
# Source integrity controls run against isolated copies, without editing the snapshot.
unset RUSTC_WRAPPER RUSTC1816_DIR
mkdir -p "$R/probe/src" "$R/bad-home"
cp docs/evidence/1816/capture-r2/identity/Cargo.toml "$R/probe/"
cp docs/evidence/1816/capture-r2/identity/src/lib.rs "$R/probe/src/"
cp -a "$R/vendor" "$R/bad-vendor"
printf '[source.crates-io]\nreplace-with="vendored-sources"\n[source.vendored-sources]\ndirectory="%s/bad-vendor"\n' "$R" > "$R/bad-home/config.toml"
export CARGO_HOME=$R/bad-home
mv "$R/bad-vendor/uuid-1.29.3" "$R/held-uuid"
set +e
cargo check --offline --features prusti-contracts/prusti --manifest-path "$R/probe/Cargo.toml" --target-dir "$R/missing-target" > "$E/missing.stdout" 2> "$E/missing.stderr"
code=$?
set -e
echo "$code" > "$E/missing.exit"
test "$code" = 101
rg -q 'no matching package named `uuid` found' "$E/missing.stderr"
mv "$R/held-uuid" "$R/bad-vendor/uuid-1.29.3"
printf '\n// integrity mutant\n' >> "$R/bad-vendor/cfg-if-1.0.5/src/lib.rs"
set +e
cargo check --offline --features prusti-contracts/prusti --manifest-path "$R/probe/Cargo.toml" --target-dir "$R/corrupt-target" > "$E/corrupt.stdout" 2> "$E/corrupt.stderr"
code=$?
set -e
echo "$code" > "$E/corrupt.exit"
test "$code" = 101
rg -q 'has changed' "$E/corrupt.stderr"
# Existing output must refuse before changing the successful snapshot.
sha256sum "$P/Cargo.toml" "$P/Cargo.lock" > "$E/refusal.before.sha256"
set +e
/tmp/panini1816-pin docs/evidence/1816/metadata-r1/packages.tsv "$P" > "$E/refusal.stdout" 2> "$E/refusal.stderr"
code=$?
set -e
echo "$code" > "$E/refusal.exit"
test "$code" = 101
sha256sum "$P/Cargo.toml" "$P/Cargo.lock" > "$E/refusal.after.sha256"
cmp "$E/refusal.before.sha256" "$E/refusal.after.sha256"
echo 'PASS restored offline identity0/negation101; driver executed; stable tool/source readbacks; missing/corrupt/existing controls rejected'
