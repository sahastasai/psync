# Per-argument writes: which parameter a callee writes through (#1278)

## See it how it is
The macro's token rule treats every `&mut place` and every handle passed to a call as written,
so `peek(&mut s)` ordered against readers of `s` even when `peek` only reads. I first assumed the
MIR driver already recorded per-parameter writes; it records only interior-mutability writes
behind a parameter (`state:` facts), not plain stores through `*_j`. So the change has four parts:
a MIR pass in `psync-check` that computes `writes_args` per local callee (stores through a
parameter, callee summaries, opaque means unknown), an optional sixth facts column (omitted when
unknown; union over builds, unknown wins), its parser in `psync-graph/src/facts.rs`, and
`narrowed()`/`scan_arguments()` in `access.rs`, which read an argument outside `writes_args` as a
read. Facts only narrow; they never add a write.

Tested: fixture `mutargs` pins `""`, `"0"` and `"1"`; `facts_narrow_mut_arguments_to_the_written_parameters`
passes (psync-graph `--features cli` 102, `--lib` 77). The mutant that drops the narrowing
(`.clone().filter(|_| false)`) fails that test on its assertion (`{"a","d","h"}` vs `{"a"}`).

## See it better than it is
The first mutant (`.writes_args.filter(..)` before `.clone()`) failed to compile (E0507), so its
nonzero exit proved nothing. A mutant must compile and fail on an assertion; check the failure
line, not just the exit code.

## Make it how you see it
- Mutant scripts print the failing test name and require `1 failed`, never only `rc != 0`.
- Read what the driver already emits before designing a new fact column.
- Method calls (`x.f(..)`, receiver = 0) are still on the token rule; narrow them next.
