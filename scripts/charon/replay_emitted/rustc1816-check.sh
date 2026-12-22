# Regression check for rustc1816 (RUSTC_WRAPPER), written apart from its code.
# Checks exact argv bytes, stdio, exit status (0/1/101/7/SIGTERM), spawn-time input
# hashes, PATH resolution, and refusal without a capture directory.
# Usage: bash rustc1816-check.sh /abs/rustc1816 /abs/new-scratch   (exit 0 = pass)
set -u
bin=$1 s=$2
fail() { echo "FAIL: $*"; exit 1; }
test ! -e "$s" || fail "scratch exists: $s"
mkdir -p "$s" || fail mkdir
fake=$s/fake.sh
cat > "$fake" <<'EOF'
#!/usr/bin/env bash
printf '%s\0' "$0" "$@" > "$FAKE_SEEN"
printf OUT; printf ERR >&2
[ "$FAKE_EXIT" = TERM ] && kill -TERM $$
exit "$FAKE_EXIT"
EOF
chmod +x "$fake"
printf dep > "$s/dep.rlib"; printf dep2 > "$s/dep2.rmeta"
args=("a b" "" $'x\ny' $'\xff' --extern "dep=$s/dep.rlib" "--extern=dep2=$s/dep2.rmeta" --extern nopath)
printf '%s\0' "$fake" "${args[@]}" > "$s/want.argv"
sha256sum -- "$fake" "$s/dep.rlib" "$s/dep2.rmeta" > "$s/want.sha256" || fail sha256sum

n=0
for want in 0 1 101 7 TERM; do
  n=$((n + 1)); cap=$s/cap$n
  mkdir "$cap" || fail "mkdir $cap"
  FAKE_SEEN=$s/seen$n FAKE_EXIT=$want RUSTC1816_DIR=$cap "$bin" "$fake" "${args[@]}" > "$s/out$n" 2> "$s/err$n"
  rc=$?
  case $want in TERM) expect=143 text="signal 15" ;; *) expect=$want text=$want ;; esac
  [ "$rc" = "$expect" ] || fail "case $want: rc $rc, expected $expect"
  recs=("$cap"/*)
  [ "${#recs[@]}" = 1 ] || fail "case $want: ${#recs[@]} records"
  d=${recs[0]}
  cmp -s "$d/argv.bin" "$s/want.argv" || fail "case $want: recorded argv differs"
  cmp -s "$s/seen$n" "$s/want.argv" || fail "case $want: compiler saw different argv"
  [ "$(cat "$d/exit.txt")" = "$text" ] || fail "case $want: exit.txt $(cat "$d/exit.txt")"
  [ "$(cat "$s/out$n")" = OUT ] || fail "case $want: stdout"
  [ "$(cat "$s/err$n")" = ERR ] || fail "case $want: stderr"
  cmp -s "$d/inputs.sha256" "$s/want.sha256" || fail "case $want: input hashes"
  echo "case $want: rc $rc, argv/stdio/exit/hashes exact"
done

mkdir "$s/cap-path" || fail mkdir
PATH=$s:$PATH FAKE_SEEN=$s/seen-path FAKE_EXIT=0 RUSTC1816_DIR=$s/cap-path "$bin" fake.sh x > /dev/null 2>&1 || fail "PATH case rc $?"
recs=("$s/cap-path"/*)
[ "$(head -c 64 "${recs[0]}/inputs.sha256")" = "$(head -c 64 "$s/want.sha256")" ] || fail "PATH case: compiler hash"
[ "$(cut -c67- "${recs[0]}/inputs.sha256")" = "$fake" ] || fail "PATH case: resolved path"
echo "PATH case: bare compiler name resolved and hashed"

env -u RUSTC1816_DIR FAKE_SEEN=$s/seen-refuse FAKE_EXIT=0 "$bin" "$fake" x > /dev/null 2>&1
rc=$?
[ "$rc" != 0 ] || fail "refusal case: rc 0"
test ! -e "$s/seen-refuse" || fail "refusal case: compiler ran"
echo "refusal case: rc $rc, compiler not started"
echo "RUSTC1816 CHECK PASS"
