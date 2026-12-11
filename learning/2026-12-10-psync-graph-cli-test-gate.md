# Copied test command was not re-checked: psync-graph lib tests and the cli feature

## See it how it is

The lane brief's validation list says `cargo test -p psync-graph --features cli --lib`
(as CI), and adds that without `cli` the lib tests do not compile because `touches.rs`
uses `crate::cli`. While checking the 15-branch stack in scratch worktree (board #391,
simulated merge `d1d9ec4` on `origin/main` 0119547), the `--features cli` run passed:
98 lib tests, `/tmp/vyasa-391-t3b.log`. I did not re-run the plain `cargo test -p psync-graph`
variant that the brief warns about, so the failure mode is recorded from the brief, not
measured by me.

When I then looked for the gate on the current worktree head `1007169`, a literal
`crate::cli` search over `psync-graph` (quoted `--include='*.rs'`) returned no matches, and
there is no `touches.rs` under `psync-graph/` at that path. So the sentence in the brief
describes some tree I did not confirm. The command was copied forward without a check.

Two shell details cost time on the way. An unquoted `--include=*.rs` in zsh aborts with
"no matches found"; quote the glob. Also, `$R cmd` with `R="systemd-run ..."` is not
word-split in zsh and exits 127; use a function instead.

Evidence: `/tmp/vyasa-391-t3b.log` (98 passed); the grep run on `1007169` (no match).

## See it better than it is

Before a validation command goes into a brief, run it on the tree it names and keep the
log next to the claim. A sentence like "touches.rs uses crate::cli" is a claim about
code, so it should be checked against the file the same day it is written. A green run with
the feature on says nothing about the run with it off, so write down which of the two was
observed.

## Make it how you see it

- Next action: on a checkout of the stack branch, run `cargo test -p psync-graph --lib`
  (no feature) under `systemd-run --user --scope -p MemoryMax=6G -p MemorySwapMax=0`,
  record the exit code, and then correct BRIEF_VYASA.md line 67 with the result.
- Next action: find which branch has the `touches.rs` that the brief means, and note its path
  in the brief.
- Until then, the validation list in the brief is the feature-on command only, labelled as
  observed on the simulated stack `d1d9ec4`.

## Update 2026-12-11: measured, and the book had the same unchecked command (board #777)

**Tested** on `github/main` 9c6595b (trs job `j261211012921125-2860267-0`, worktree
`claude/psync-book-contrib-cli`):

- `cargo test -p psync-graph --lib --no-run` with no features exits 101 with
  `error[E0433]: cannot find cli in crate` at `psync-graph/src/touches.rs:201`. The
  `#[cfg(test)] mod tests` at line 195 calls `crate::cli`, which `lib.rs` gates behind
  `#[cfg(feature = "cli")]`.
- `cargo test -p psync-graph --features cli` exits 0: 99 lib tests pass, and the examples build.

So the brief was right about the failure. The open question above ("is there a `touches.rs`?") came from
searching the wrong worktree. The book and the README still told readers to run the
no-feature command in six places: contributing/index.md, contributing/tests.md (twice),
foundations/index.md, reference/tools.md and README.md. A new contributor following the
contributing chapter would have met a compile error on the first command.

Better: a command printed in the book is a claim like any other. The fact-check that found this
one compared each command with CI's step (`--features cli --lib`), and then ran both variants.

Done: all six places now say `--features cli`. I kept the command without `--lib`, so it still
builds the Foundations examples, as the text says it does. Still open: a gate that runs
every `cargo test` line in the book's code blocks is not built. Until it is, fact-check runs
(board #777) cover it.

## 2026-12-11: repair the feature boundary (Sarasvati #792)

### See it how it is

Tested source inspection at base `5485d18` confirms that the `touches.rs` test
helper calls `crate::cli::{function_at, options_of}`, while `lib.rs` exports that
module only with `cli`. Three fixtures depend on those helpers and source-line
locations. The independent template-matching test does not. The fix gates the
three fixtures and their helpers/constants individually, keeping template coverage
in both configurations. Production code and existing CLI assertions are unchanged.

### See it better than it is

The earlier book correction documented the working feature-on command, but left
the feature-off library target broken. A feature-on pass does not test feature
isolation. Gating the whole test module would also discard independent coverage.
The assumption to question was that every test in the module needs CLI support.

### Make it how you see it

The same change adds an explicit no-default-features library test to CI and
explains both commands in the contributor book. Acceptance requires both
`cargo test -p psync-graph --no-default-features --lib` and
`cargo test -p psync-graph --features cli --lib` to pass. The local governed run is
TRS `j261211063251405-730814-0` (tested, 2026-12-11): no-default-features
`--lib` rc0, 75 passed; `--features cli --lib` rc0, 99 passed. (The earlier job
`j261211062352324-659182-0` was not used as evidence.)
`git diff --check` passed. Prusti: not run; Lean: not run. This test-configuration
change makes no new formally verified Rust or scheduling-property claim.

Open action: publish the exact candidate and wait for all required CI checks before merging. Production book publication
remains gated; a local build is not evidence of publication.
