# Prefetch exit regression (sarasvati #1228)

## See it how it is

Request: "prefetch guard as speculation exit (Exits.lean)" with a body writing the
next read. At baseline 3025c55 the implementation already exists: `exits_commit`,
`guardX_exit_none`, `guard_exits_commit`, and `guard_fires_on_mutant`.
The new literal-exit fixtures prefetch item 1 (input 4, saved location 5), then
write input 4: the saved value is 0, the current read is 1, and the exit is `some 1`.
The control writes unrelated location 8 and expects `none`.
These mutations are outside `wCfg`'s rests: `OpCfg.hrp` forbids claiming the
conflicting write is an accepted rest. The existing generic mutant covers that
conflict without this static premise. P5/emitted Rust correspondence stays open.

Missed: the first gate rejected pipeline syntax inside a proposition. Parenthesize
the selected operation before `.run`; retain `panini/c1228/guard-first-fail.log`.
Question that catches it: which expression is being compared?
Governed consult timed out (124); no independent verdict.

## See it better than it is

Inspect existing definitions before treating an open board entry as missing code.
A guard theorem, its literal-exit regression, and emitted runtime validation are
different evidence. A fresh-state premise cannot stand for an arbitrary bad body.

## Make it how you see it

Added `input_write_fires` and `unrelated_write_silent` to the already integrated
`LoopGuard` module, with axiom reports in the existing CI gate. Lean gate result
and remaining work are recorded in the lane checkpoint; do not infer success from
submission. No Rust or RHDL code changed; Prusti scope is not exercised.

## Source-mutation gate (step 4)

**Tested:** `verify/gates/loopguard-srcmut.sh` (trs j261212162551741-1454584-0, exit 0,
`C1228_SRCMUT_PASS`). Control: unmodified `LoopGuard.lean` elaborates, no `sorryAx`.
Mutant A (`guardX` exit `else none`, `exit_dep` still provable) errors inside
`input_write_fires` (and `guardX_exit_none`). Mutant B (`guardStep` keeps a stale
prefetch) errors inside `guard_eq_spec`. The gate checks error *line ranges* rather than
any error, so a mutant failing for an unrelated reason does not count.
Question that catches a vacuous mutant gate: does the failure land in the theorem that
names the property?
