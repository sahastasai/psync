# Verification procedure only; invoke under trs from own repository root.
set -euo pipefail
R=/nix/store/90ljbla2hjxx5w372fcwsl82i5pvn771-rustup-1.29.0/bin/rustup
S=scripts/charon/replay_emitted
D=${1:-/tmp/panini1833-build}
F=${2:-/tmp/panini1833-refusals-r1}
"$R" run nightly-2026-08-15 rustc --edition=2024 -Dwarnings "$S/replay1833.rs" -o "$D/replay1833"
"$R" run nightly-2026-08-15 rustc --edition=2024 -Dwarnings --test "$S/replay1833.rs" -o "$D/tests"
"$D/tests" --nocapture
"$R" run nightly-2026-08-15 rustc --edition=2024 -Dwarnings "$S/audit1833.rs" -o "$D/audit1833"
"$D/audit1833" refusals "$D/replay1833" "$PWD/docs/evidence/1816/pin-r1/vendor.tar.zst" "$F"
