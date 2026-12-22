# Probe the #1632 mutant against the fresh f99d291 build made by #1631 (git archive, no reused oleans).
set -u
export PATH=$HOME/.elan/toolchains/leanprover--lean4---v4.22.0/bin:$PATH
D=/mnt/ssd/tmp/panini-1631-fresh/verify
cd "$D" || exit 1
ls .lake/build/lib/lean/Loops.olean || exit 1
lake env lean /mnt/ssrhdd/psync/panini/verify/evidence-1632/Probe.lean; prc=$?
echo "PROBE_RC=$prc"; exit $prc
