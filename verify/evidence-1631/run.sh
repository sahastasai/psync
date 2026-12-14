# Fresh build of LoopGuard/LoopRecover from git archive HEAD f99d291; no reused oleans.
set -u
TC=$HOME/.elan/toolchains/leanprover--lean4---v4.22.0/bin
export PATH=$TC:$PATH
REPO=/mnt/ssrhdd/psync/panini
EV=$REPO/verify/evidence-1631
D=/mnt/ssd/tmp/panini-1631-fresh
test ! -e "$D" || { echo "dir exists: $D"; exit 1; }
mkdir -p "$D" || exit 1
git -C "$REPO" rev-parse HEAD
git -C "$REPO" archive f99d291 verify | tar -x -C "$D" || exit 1
cd "$D/verify" || exit 1
test ! -e .lake || { echo "unexpected .lake"; exit 1; }
lake --version; lean --version
lake build LoopGuard LoopRecover; brc=$?
echo "BUILD_RC=$brc"
[ $brc -eq 0 ] || exit 1
lake env lean "$EV/Probe.lean"; prc=$?
echo "PROBE_RC=$prc"
ls .lake/build/lib/lean/LoopGuard.olean .lake/build/lib/lean/LoopRecover.olean || exit 1
exit $prc
