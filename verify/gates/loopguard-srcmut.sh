# Source-mutation gate for #1228: two guard mutants must fail at their named theorems; the control must pass.
set -u
V=/mnt/ssrhdd/psync/panini/verify
D=/mnt/ssrhdd/handoff/panini/c1228
T=$HOME/.elan/toolchains/leanprover--lean4---v4.22.0/bin
export PATH=$T:$PATH
W=$(mktemp -d /tmp/c1228mut.XXXXXX) || exit 2
cd "$V" || exit 2
"$T/lake" build LoopGuard > "$D/srcmut-prebuild.log" 2>&1 || { echo PREBUILD_FAIL; exit 2; }
src=LoopGuard.lean
# mutant A: guardX exit never fires (exit_dep still provable, so only the exit's meaning changes)
a='  exit s := if (c.p i).run s = s then none else some i'
# mutant B: guardStep keeps a stale prefetch
b='(g i (if w.2 i = f i w.1 then w.2 i else f i w.1) w.1, w.2)'
[ "$(command grep -cF "$a" $src)" = 1 ] || { echo ANCHOR_A; exit 2; }
[ "$(command grep -cF "$b" $src)" = 1 ] || { echo ANCHOR_B; exit 2; }
cp $src "$W/Control.lean"
python3 -I - "$src" "$W" "$a" "$b" <<'PY' || exit 2
import sys; s,w,a,b=sys.argv[1:]; t=open(s).read()
open(w+'/MutA.lean','w').write(t.replace(a,a.replace('some i','none')))
open(w+'/MutB.lean','w').write(t.replace(b,b.replace('else f i w.1','else w.2 i')))
PY
fail=0
run() { "$T/lake" env "$T/lean" "$W/$1.lean" > "$D/srcmut-$1.log" 2>&1; echo $?; }
line() { command grep -n "^theorem $1" $src | cut -d: -f1; }
rc=$(run Control); echo "control rc=$rc"
[ "$rc" = 0 ] || fail=1
command grep -q sorryAx "$D/srcmut-Control.log" && { echo CONTROL_SORRY; fail=1; }
# A must error inside input_write_fires (lines [iw, uw))
rc=$(run MutA); echo "mutA rc=$rc"; [ "$rc" != 0 ] || fail=1
iw=$(line input_write_fires); uw=$(line unrelated_write_silent)
hitA=$(command grep -oE "MutA.lean:[0-9]+:[0-9]+: error" "$D/srcmut-MutA.log" | cut -d: -f2 | awk -v lo=$iw -v hi=$uw '$1>=lo && $1<hi' | wc -l)
echo "mutA errors in input_write_fires: $hitA"; [ "$hitA" -ge 1 ] || fail=1
# B must error inside guard_eq_spec
ge=$(line guard_eq_spec); gn=$(command grep -n "^structure GCfg" $src | cut -d: -f1)
rc=$(run MutB); echo "mutB rc=$rc"; [ "$rc" != 0 ] || fail=1
hitB=$(command grep -oE "MutB.lean:[0-9]+:[0-9]+: error" "$D/srcmut-MutB.log" | cut -d: -f2 | awk -v lo=$ge -v hi=$gn '$1>=lo && $1<hi' | wc -l)
echo "mutB errors in guard_eq_spec: $hitB"; [ "$hitB" -ge 1 ] || fail=1
rm -rf "$W"
[ "$fail" = 0 ] && echo C1228_SRCMUT_PASS
exit $fail
