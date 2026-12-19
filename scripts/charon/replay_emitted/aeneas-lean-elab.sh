# Diagnostic (#1737): elaborate the Aeneas b89ab1e Lean output for the V1 replay variant
# against the Aeneas Lean library of the same source, and print the axioms of each def.
# Usage: bash aeneas-lean-elab.sh OUT_DIR   (OUT_DIR on SSD, must not exist)
set -euo pipefail
out=${1:?OUT_DIR}
test ! -e "$out" || { echo "refuse: $out exists"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
src=/nix/store/bhiil8q88ss4mz3sg88h66mfkjdv29vl-source/backends/lean   # Aeneas b89ab1e (src/ == drv src)
mathlib_local=/mnt/ssrhdd/work/atlas/proofs/.lake/packages/mathlib  # has fc4f59e objects
gen=$repo/docs/evidence/1737/aeneas-20261219/V1_inline_empty_match/ReplaySync1737.lean
export PATH=$HOME/.elan/toolchains/leanprover--lean4---v4.36.0/bin:$PATH
export GIT_CONFIG_GLOBAL=/dev/null

mkdir -p "$out"; cp -r "$src" "$out/proj"; chmod -R u+w "$out/proj"; cd "$out/proj"
lean --version | tee "$out/versions.txt"
rev=$(python3 -c "import json;print([p['rev'] for p in json.load(open('lake-manifest.json'))['packages'] if p['name']=='mathlib'][0])")
mkdir -p .lake/packages
git clone -q --no-checkout "$mathlib_local" .lake/packages/mathlib
git -C .lake/packages/mathlib checkout -q "$rev"
git -C .lake/packages/mathlib remote set-url origin https://github.com/leanprover-community/mathlib4.git
echo "mathlib $rev" >> "$out/versions.txt"

lake exe cache get > "$out/cache.log" 2>&1 || { echo "cache get rc=$?"; tail -20 "$out/cache.log"; exit 3; }
lake build Aeneas > "$out/build.log" 2>&1 || { echo "build rc=$?"; tail -40 "$out/build.log"; exit 4; }

cp "$gen" ReplaySync1737.lean
cat >> ReplaySync1737.lean <<'EOF'

end
#print axioms replay_sync1737.replay_state
#print axioms replay_sync1737.replay
#print axioms replay_sync1737.sequential
EOF
sha256sum "$gen" ReplaySync1737.lean > "$out/sha256.txt"
rc=0; lake env lean ReplaySync1737.lean > "$out/elab.log" 2>&1 || rc=$?
echo "elab_rc=$rc" | tee "$out/summary.txt"
command grep -c 'sorry' "$out/elab.log" | sed 's/^/sorry_mentions=/' | tee -a "$out/summary.txt" || true
cat "$out/elab.log"
exit $rc
