# FreeOk discharged; the readiness sweep as pool steps (#1621)

## See it how it is
#1619 proved the slot pool simulates `LoopSlots` *assuming* `FreeOk`. Rust `advance`
starts with an empty free stack and pushes `s` only after `slot.future.set(None)`,
which is exactly `PStep.complete`. So `FreeOk` holds at `Pool.init` (`init_freeOk`) and
`psteps_sim` carries it: `run_sim` needs no assumption. `push_live_mutant` shows a push
without the clear breaks it. The `woken` sweep is a fold over `0..slots.len()` that
completes ready live slots (`sweep`); skipping is no step, so `sweep_steps` and
`sweep_sim` hold for any `ready` (woken flags only choose which steps happen).
Tested: trs j261214014325097-2375797-0 GATE1621_PASS, axioms ⊆ {propext, Quot.sound}.

## See it better than it is
The invariant was already inductive in #1619; the discharge was one line. Asking
"where does the hypothesis come from in the code?" at #1619 time would have closed both.

## Make it how you see it
When a simulation theorem takes an invariant hypothesis, prove the init case in the
same PR. Open: a Rust-to-model correspondence (Charon/Aeneas) is still not claimed.
