# rustc1816 audit: format, warning-free build, regression check, and two mutants
# that the check must reject. Run from the worktree root: bash docs/evidence/1816/compiler-boundary/audit.sh OUTDIR
set -u
o=$1 src=scripts/charon/replay_emitted/rustc1816.rs chk=scripts/charon/replay_emitted/rustc1816-check.sh
fail() { echo "AUDIT FAIL: $*"; exit 1; }
test ! -e "$o" || fail "outdir exists"
mkdir -p "$o" || fail mkdir
rustfmt --edition 2024 --check "$src" || fail rustfmt
rustc --edition 2024 -D warnings "$src" -o "$o/rustc1816" || fail build
bash "$chk" "$o/rustc1816" "$o/s-good" || fail "check rejected the real wrapper"
mutate() { # name, sed expression; the mutant must differ, build, and be rejected
  sed "$2" "$src" > "$o/$1.rs"
  cmp -s "$src" "$o/$1.rs" && fail "$1: mutation not applied"
  rustc --edition 2024 "$o/$1.rs" -o "$o/$1" 2> /dev/null || fail "$1: build"
  bash "$chk" "$o/$1" "$o/s-$1" > "$o/$1.log" 2>&1
  rc=$?
  [ "$rc" = 1 ] || fail "$1: check rc $rc, expected 1"
  echo "mutant $1 rejected: $(tail -n 1 "$o/$1.log")"
}
mutate drop-first-arg 's/Command::new(compiler).args(args)/Command::new(compiler).args(\&args[1..])/'
mutate exit-zero 's/(Some(c), _) => (format!("{c}\\n"), c)/(Some(c), _) => (format!("{c}\\n"), 0)/'
echo "RUSTC1816 AUDIT PASS"
