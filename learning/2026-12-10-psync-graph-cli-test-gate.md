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
