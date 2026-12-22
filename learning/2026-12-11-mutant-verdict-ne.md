# Mutant theorems state their verdict (#912)

## See it how it is
Eleven `*_breaks` theorems pinned the loop's value and the mutant's (e.g. `= 5 ∧ = 8`) but never
said they differ; a reader had to compare literals. `LoopMutant.pins_ne`/`pins_ne'` turn two pins
plus `x ≠ y` on literals into `a = x ∧ b = y ∧ a ≠ b`, so each proof gains one line,
`refine pins_ne ?_ (by decide)`, and the old proof runs unchanged on the old goal.
**Tested:** trs j261211193204975-1667346-0, `lake build All` rc0; flipping `≠` to `=` in
`never_bump_breaks` is rejected (decide proves it false).

## See it better than it is
State the verdict when writing the mutant; a pin without `≠` is a value, not a failure.

## Make it how you see it
New mutant theorems end with `∧ a ≠ b` via `pins_ne`.
