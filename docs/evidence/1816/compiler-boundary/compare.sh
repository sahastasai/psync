# Check a native-run TAG: every recorded rustc process finished; every --extern has a
# spawn-time hash (`--extern NAME` without a path has none); recorded package set = Cargo's Compiling/Checking lines; and report
# the difference from the formal capture-r1 package list. Usage: bash compare.sh TAG
set -u
D=$(dirname "$0") ; E=$D/$1
fail() { echo "COMPARE FAIL: $*"; exit 1; }
n=0
for r in "$E"/capture/*; do
  n=$((n + 1))
  test -s "$r/exit.txt" || fail "$r: no exit.txt"
  ext=$(tr '\0' '\n' < "$r/argv.bin" | awk 'p && /=/ {n++} {p = ($0 == "--extern")} END {print n + 0}')
  hashes=$(wc -l < "$r/inputs.sha256")
  [ "$hashes" = $((${ext:-0} + 1)) ] || fail "$r: $hashes hashes for ${ext:-0} externs"
done
[ "$n" -gt 0 ] || fail "no records"
for r in "$E"/capture/*; do
  name=$(sed -nE 's/^CARGO_PKG_NAME=Some\("(.*)"\)$/\1/p' "$r/env.txt")
  ver=$(sed -nE 's/^CARGO_PKG_VERSION=Some\("(.*)"\)$/\1/p' "$r/env.txt")
  [ -n "$name" ] && printf '%s\t%s\n' "$name" "$ver"
done | sort -u > "$E/recorded-packages.tsv"
sed -nE 's/^ *(Compiling|Checking) ([^ ]+) v([^ ]+).*/\2\t\3/p' "$E/cargo.stderr" | sort -u > "$E/cargo-packages.tsv"
[ -s "$E/cargo-packages.tsv" ] || fail "no Compiling/Checking lines"
cmp -s "$E/recorded-packages.tsv" "$E/cargo-packages.tsv" || fail "recorded set differs from Cargo lines"
sort -u "$D/../compiled-packages.tsv" > "$E/formal-packages.sorted.tsv"
diff "$E/formal-packages.sorted.tsv" "$E/recorded-packages.tsv" > "$E/formal-vs-native.diff"
echo "records $n; packages $(wc -l < "$E/recorded-packages.tsv") (= Cargo lines); formal $(wc -l < "$E/formal-packages.sorted.tsv"); formal-vs-native diff lines $(rg -c '^[<>]' "$E/formal-vs-native.diff" || echo 0); cargo exit $(cat "$E/cargo.exit")"
echo "COMPARE PASS"
