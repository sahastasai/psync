# #1737 source-bound state experiment receipts

**Tested scope:** source syntax freshness and finite Rust execution on the
captured single-prefix/synchronous-rest example. The prefix call uses supplied
ready read outcomes. The observer retains both return status and carried Vec.
Production emitter/runtime bytes are unchanged. No universal source refinement
or whole-loop gen_ok is established.

| Run | Actual command | Exit | Classification |
|---|---|---:|---|
| r1 j261218042122223-3870629-0 | `bash scripts/charon/replay_emitted/state-gate.sh` |101| Failed direct constructed/reparsed AST Eq; diagnostic retained |
| r2 j261218042521870-3897712-0 | same gate before mutant extension |0| 45 root+2 legacy+4 state tests,1,023 finite cases |
| r3 j261218043510345-3965404-0 | extended state gate |0| baseline compiles/passes, six compiling mutants rejected |
| r4 j261218044120122-4009968-0 | extended state gate, then raw Prusti |101 overall| State phase passes46root+2legacy+4state+6mutants; actual raw Prusti fails101 |
| r5 j261218045343272-4103075-0 | `bash scripts/charon/replay_emitted/probe-sync.sh` |101| Sync-only Prusti isolates mutable-Vec loop permission diagnostic |

**Measured:** r4 peak0.67GiB/47CPU-s; r5 peak0.53GiB/37CPU-s. Terminal receipts
retain admission times and resource measurements. No productivity inference.

**Tested controls:** error-write and error-clear preserve the old return-only
checks while violating retained state. Prefix wrong-error/value also evade the
old handwritten encoder tests. Reverse and drop-rest fail both observers. Every
mutant compiles first and fails all three intended state obligations; baseline
passes first. `mutants.rs` deterministically rebuilds the six cases. The
`mutant-runs` logs are the r4 replay; they are not formal proof receipts.

**Formal status:** Prusti semantic postcondition/negation probes and strict Lean
value refinement remain missing. Raw Prusti failures do not prove the code
incorrect or justify trusting unsupported functions. Prusti's coroutine encoding
failure is distinct from the synchronous Vec permission diagnostic. No gate was
weakened and no allowed-axiom rule changed.

**Consult:** the governed research attempt timed out124 during startup with no
findings; no independent review is claimed. Raw startup output is retained only
in the lane's private checkpoint directory.

**Source identity:** final-source.sha256 (added after extraction closure) records
the exact current experiment and receipt inputs. Historical r1/r2/r3 commands
precede later test additions, as their logs and commits show.

**r6 Charon extraction (consumed 2026-12-18):** trs j261218050638328-5803-0
ran 05:38:55-05:39:13Z, exit0 (`r6.log`, `r6-trs.log`, `charon-sync.log`).
Charon0.1.341 extracted the retained sync source with `has_errors=false`;
`charon-sync.sha256` binds the ignored LLBC (e31d1b62...) to the exact sources.
`llbc2lean.py` then exits1 with `KeyError: 0` (`llbc2lean-sync.stderr`): it
reads names as flat lists, while 0.1.341 hash-conses them as linked
`{parent, elem}` paths. This is a translator schema mismatch, measured, and
precedes any construct question. Extraction is not a Lean proof.

**LLBC inventory (tested, read-only):** `scripts/charon/replay_emitted/inventory-sync.sh`
re-checks the LLBC digest, resolves 0.1.341 names and writes
`llbc-inventory.json`. `replay_state` has a Structured body with one loop and
calls `Vec::push`, `Vec::into_iter`, `IntoIter::next`, `Option::unwrap`,
`Result::branch`/`from_residual` and the local `rt` helpers. All nine reached
`core`/`alloc` functions are `Opaque` in this LLBC. A source-derived Lean value
refinement must therefore state their behaviour as explicit, checked
assumptions (or obtain bodies), which the allowed-axiom gate must see; nothing
here supplies them. `llbc-inventory-check.txt` records the recorded-facts check
(REAL_OK) and its negation control: the same check rejects a copy with the loop
nodes removed (NOLOOP_REJECTED). This is a finite structural check, not semantics.

**Translator after linked-name support (tested):** `llbc2lean.py` now flattens
0.1.341 linked names on load (flat names from older Charon are untouched) and
reports a `Switch` on a non-operand scrutinee as `Unsupported` instead of a
`KeyError`. Rerun on the same LLBC (`llbc2lean-sync-linked.stderr`, rc1):
`enc: unsupported: switch on Discriminant (enum match)`. In 0.1.341 a `match`
on `Result` is a `Switch` on the place's discriminant; the footprint
translator has no enum-match or value semantics. Both edits change behaviour
only on inputs that previously crashed (by inspection, construal); the
committed `verify/Charon*.lean` regeneration check needs their original LLBC
and was not rerun in this pass.

