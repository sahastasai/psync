#!/usr/bin/env bash
# Builds https://psync.used.rs into book/book/: the book, and the Rustdoc of every crate
# (public API and internals) under /api/. Deploy with scripts/deploy-book.sh.
set -euo pipefail
cd "$(dirname "$0")/.."
# Fail fast, before any slow build: a dangling `.lake` symlink (its target disk unmounted or
# cleaned) makes Lake fail late, after the book and Rustdoc builds.
LAKE_DIR=verify/docbuild/.lake
if [[ -L "$LAKE_DIR" && ! -d "$LAKE_DIR" ]]; then
  echo "build-site: $LAKE_DIR -> $(readlink "$LAKE_DIR") is missing; create it or remove the link" >&2
  exit 1
fi
# A drifted UnicodeBasic pin fails only after the slow builds, when Lean loads its dynlib (#1073).
scripts/check-docbuild-pins.sh
mdbook_build() { if command -v mdbook >/dev/null; then mdbook build; else nix-shell -p mdbook --run 'mdbook build'; fi; }
(cd book && mdbook_build)

# The playground (book/src/playground.md): psync-graph compiled to WebAssembly. A toolchain whose
# linker for wasm32 is missing (a distribution rustc without lld) can point
# CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_LINKER at the rust-lld of a rustup toolchain.
if [[ -z "${CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_LINKER:-}" ]] && ! command -v rust-lld >/dev/null \
  && ! command -v lld >/dev/null; then
  LLD=$(ls "$HOME"/.rustup/toolchains/*/lib/rustlib/*/bin/rust-lld 2>/dev/null | head -1 || true)
  [[ -n "$LLD" ]] && export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_LINKER="$LLD"
fi
cargo build --release -p psync-play --target wasm32-unknown-unknown
mkdir -p book/book/playground
cp "${CARGO_TARGET_DIR:-$PWD/target}/wasm32-unknown-unknown/release/psync_play.wasm" book/book/playground/

# Build output follows CARGO_TARGET_DIR (keep it on a fast disk). psync-check builds with another
# toolchain, so it gets a directory of its own: PSYNC_CHECK_TARGET_DIR, by default next to it.
TARGET=${CARGO_TARGET_DIR:-$PWD/target}
if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
  CHECK_TARGET=${PSYNC_CHECK_TARGET_DIR:-$(dirname "$CARGO_TARGET_DIR")/psync-check}
else
  CHECK_TARGET=${PSYNC_CHECK_TARGET_DIR:-$PWD/psync-check/target}
fi

# Any rustdoc warning fails the build: check-api-links.sh only sees links that rustdoc emitted, so a
# broken intra-doc link (rendered as plain text, #1510) passes it. RUSTDOCFLAGS reaches rustdoc only,
# not rustc or Lean, whose linter warnings stay warnings.
export RUSTDOCFLAGS="${RUSTDOCFLAGS:-} -D warnings"
# The workspace crates: psync, psync-macros, psync-graph (internals included, for contributors).
cargo doc --no-deps --no-default-features --features std -p psync -p psync-macros -p psync-graph \
  --document-private-items
# psync-check links rustc's internals, so it builds with its pinned nightly.
rustup_run() { if command -v rustup >/dev/null; then "$@"; else nix-shell -p rustup --run "$*"; fi; }
(cd psync-check && CARGO_TARGET_DIR="$CHECK_TARGET" rustup_run cargo doc --no-deps --document-private-items)

# The Lean proofs, with doc-gen4 (theorem statements in LaTeX, rendered by MathJax). The first
# build fetches and compiles doc-gen4 (several minutes); later builds take seconds.
LEAN_BIN=${LEAN_BIN:-$HOME/.elan/toolchains/leanprover--lean4---v4.22.0/bin}
# doc-gen4 links each declaration to its source on GitHub; see scripts/docgen-origin.sh.
SHIM_DIR=$(mktemp -d)
trap 'rm -rf "$SHIM_DIR"' EXIT
source scripts/docgen-origin.sh
configure_docgen_origin "$SHIM_DIR"
(cd verify/docbuild && PATH="$LEAN_BIN:$PATH" lake build PsyncVerify:docs GeneratedCerts:docs)

LEAN_DOC_SRC=verify/docbuild/.lake/build/doc
[[ -d "$LEAN_DOC_SRC" ]] || { echo "build-site: Lake wrote no $LEAN_DOC_SRC" >&2; exit 1; }
rm -rf book/book/api && mkdir -p book/book/api
cp -r "$TARGET/doc/." book/book/api/
mkdir -p book/book/api/check && cp -r "$CHECK_TARGET/doc/." book/book/api/check/
mkdir -p book/book/api/lean
# An absolute destination: `.lake` may be a symlink to another disk, where `..` leads elsewhere.
LEAN_DOCS_DEST="$PWD/book/book/api/lean"
(cd "$LEAN_DOC_SRC" && find . -type f ! -name '*.hash' ! -name '*.trace' -print0 \
  | xargs -0 -I{} cp --parents {} "$LEAN_DOCS_DEST/")
cat > book/book/api/index.html <<'HTML'
<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>psync API reference</title>
<style>body{font:16px/1.5 system-ui,sans-serif;max-width:44rem;margin:3rem auto;padding:0 1rem;color:#182c3c}
a{color:#006d77}li{margin:.4rem 0}@media(prefers-color-scheme:dark){body{background:#111;color:#ddd}a{color:#6cc}}</style>
<h1>psync API reference (Rustdoc)</h1>
<p>Generated from the source, internals included. Back to <a href="../index.html">the book</a>.</p>
<ul>
<li><a href="psync/index.html">psync</a>: the attributes, the executors, runtime support for generated code</li>
<li><a href="psync_macros/index.html">psync-macros</a>: the attribute entry points</li>
<li><a href="psync_graph/index.html">psync-graph</a>: the analysis and code generation behind <code>#[psync::graph]</code></li>
<li><a href="check/psync_check/index.html">psync-check</a>: the effect model, summaries, link step, facts</li>
<li><a href="check/psync_driver/index.html">psync-driver</a>: the rustc driver (MIR summaries and checks)</li>
<li><a href="check/cargo_psync/index.html">cargo-psync</a>: the cargo subcommand</li>
<li><a href="lean/index.html">Lean proofs</a> (doc-gen4): every theorem with its statement in mathematical notation; start at <a href="lean/Schedule.html">Schedule</a>, <a href="lean/World.html">World</a>, <a href="lean/Cert.html">Cert</a>, <a href="lean/Footprint.html">Footprint</a>, <a href="lean/Specs.html">Specs</a></li>
</ul>
HTML
# rustdoc's help and settings pages link to ./index.html, which only a root crate list fills.
cat > book/book/api/check/index.html <<'HTML'
<!doctype html><meta charset="utf-8"><meta http-equiv="refresh" content="0; url=../index.html">
<title>psync API reference</title><a href="../index.html">psync API reference</a>
HTML
echo "site built in book/book (book + api/)"
