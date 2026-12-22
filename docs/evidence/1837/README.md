# #1837: review of guarded replay #1833 (c649d52e)

Single-agent review by panini (slot 2). This is **not** an independent governed
reviewer verdict. Host-tool Prusti and Lean labels from #1833 stand: the
replay is diagnostic acceptance only, never a general proof.

## Finding F1: Cargo configuration was not isolated (tested, corrected)

**Claim under review.** `replay1833` isolates Cargo by giving it a fresh
`CARGO_HOME` whose `config.toml` holds only the vendored-source replacement.

**What Cargo actually does.** Cargo reads `.cargo/config.toml` (and the legacy
`.cargo/config`) in the working directory and *every ancestor*, then
`$CARGO_HOME/config.toml`, and merges them; nearer files win. A fresh
`CARGO_HOME` therefore isolates only the last layer.

**Counterexample (tested).** `cargo-ancestor-cex/`: a crate whose `lib.rs`
fails to compile only under `--cfg foreign`, an empty isolated `CARGO_HOME`,
and an ancestor `.cargo/config.toml` setting `build.rustflags = ["--cfg",
"foreign"]`.

| run | ancestor config | exit |
|---|---|---|
| `with-ancestor` | present | 101 (`compile_error!` reached) |
| `control-no-ancestor` | renamed away | 0 |

**Why it matters here (measured).** `/home/sahasta/.cargo/config.toml` exists
and sets `[env] RUST_MIN_STACK`. Any replay output under `/home/sahasta` would
have merged it silently; the compiler recorder (`rustc1816`) captures only a
fixed env subset and argv, and `audit()` checks neither for foreign flags. The
accepted #1833 run r2 used `/tmp/panini1833 replay-r2`; `/tmp/.cargo` and
`/.cargo` do not exist, so **r2 is not affected** (checked at review time,
not historically attested).

**Correction.** `no_ancestor_cargo_config` refuses when any ancestor of the
output (in `fresh_path`, before reservation) or of `work` (again, before the
capture) has `.cargo/config` or `.cargo/config.toml`, including a dangling
symlink or unreadable entry. A check-then-run window remains (construal: a
diagnostic guard, not a sandbox).

**Controls (tested).**
- Unit test `ancestor_cargo_config_refuses`: both names, plus dangling
  symlinks; output is not created. 5/5 tests pass.
- Mutant (guard body returns `Ok(())`): that test fails, 4/5 (exit 101).
- Built binary, output under `$HOME`: refuses with
  `ancestor Cargo configuration present or unreadable:
  /home/sahasta/.cargo/config.toml`, exit 1, output not created.

## Positive control status

A full replay into `/tmp` was attempted after the change: the guard admitted
it and the build reached Prusti compilation, then failed with `ENOSPC`
(`/` 100% full, about 230 MB free; `positive-tmp-enospc.*`). This is an
environment failure, not evidence about the guard.

Rerun on `/mnt/ssrhdd/tmp/panini1837-replay-r1` (no ancestor config) with the
committed guard, `positive-r1/` (tested):
- replay exit 0: identity 0, intended negation 101, 15 versions, 60 compiler
  records, 55 prerequisite readbacks; `packages.tsv` byte-equal to #1833 r2;
  100.0 s elapsed (r2: 88.1 s; different filesystem, not a regression claim);
- `audit1833 audit` on that output: PASS (60 receipts, 15 versions, 2 exact
  diagnostics, 4 offline overflow contexts, 55 hash readbacks);
- `audit1833 refusals` with the patched binary: PASS (existing, dangling,
  wrong-archive and relative outputs refuse; no fresh output created).

## Other reviewed points (no defect found, reviewed not proved)

- Fresh-output reservation: `create_dir` is the atomic reservation; existing,
  empty and dangling outputs refuse (existing unit test).
- Archive guard: digest, listing confined to `vendor/`, no links/specials.
- Environment: `PRUSTI_*`, `GRAPH_*`, `CARGO_*`, `RUSTC*` removed in `main`.
  `RUST_MIN_STACK`/`RUSTFLAGS` are not `CARGO_*`; `RUSTFLAGS` is not removed.
  Not tested as an exploit; recorded as an open question for the next pass.

## Current continuation checks (tested)

`checks-r3.log`: all three Rust commands compile with `-Dwarnings`; the five
admission unit tests, separate audit of the saved positive output, ten corrupt
receipt controls and four output refusal controls pass. Job
`j261222163856311-1141062-0` ended 0. **Measured:** 0.11 GiB peak and 3 CPU-seconds;
this is a bounded review check, not another full verifier replay.

`checks-r2.log` retains the failed first launch (127: `/bin/bash` absent).
**Missed:** the shell path was assumed rather than checked. The corrected run
uses `/run/current-system/sw/bin/bash`; no tool installation was changed.

The new independent `env1837.rs` control compiles. Its real-Cargo runs are still
pending at this checkpoint. A separate preliminary transport probe observed an
inherited `RUSTFLAGS` value replaced with an empty value. Neither observation
establishes a general environment-isolation theorem.
