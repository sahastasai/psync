#!/bin/sh
# Regenerate the certificates of every schedule in the tests, the fixture and graph_suite, and
# verify/certified.tsv (each rewritten region and prefetched loop: certified, or why not; P1), then
# check them with Lean. Run from the repository root. The places include the compiler's facts in
# verify/facts.tsv, and each region must be validated in verify/validated.tsv (regenerate both with
# scripts/cert-facts.sh after changing a certified file).
set -e
cargo run -q -p psync-graph --features cli --bin psync-cert -- --validated verify/validated.tsv --facts verify/facts.tsv --expect-unsafe psync-check/tests/fixtures/ tests/graph.rs tests/sync.rs psync-check/tests/fixtures/hidden/app/src/lib.rs examples/graph_suite/*.rs psync-check/tests/fixtures/hidden/app/src/exit_at.rs psync-check/tests/fixtures/hidden/app/src/urls.rs psync-check/tests/fixtures/hidden/app/src/guessed.rs psync-check/tests/fixtures/hidden/app/src/requests.rs psync-check/tests/fixtures/hidden/app/src/threads.rs --table verify/certified.tsv > verify/Certs.lean
cd verify && lake build PsyncVerify GeneratedCerts
