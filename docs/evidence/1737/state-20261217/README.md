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

**Pending at bounded-pass closure:** r6 j261218050638328-5803-0, fresh pinned
Charon extraction of the retained sync source, has no terminal result as of
2026-12-18T05:20Z. It is queued on scheduler I/O admission. Its existence is
continuation state, not passing evidence. Consume the same request before any
retry; the checkpoint contains the exact script and expected artifacts.
