import Family

/-!
# The family's one chip premise (D135)

Vera's `ChipText` (fv/vera-ontology `EdForgeGen/ChipText.lean`, 2026-11-30), unchanged inside
`namespace Family`, so that every lane (EdForge, psync, uBFT) takes the same predicate.

* `ChipText model impl c`: at configuration `c`, the emitted object agrees with the model, step
  by step. A lane takes it as a premise and stays on standard axioms.
* Per-chip discharges live in modules under a `ChipText/` directory. `#family_check` reports
  their axioms on one TCB line; there they may use `Lean.ofReduceBool` (owner's D135 ruling,
  2026-11-30: `bv_decide` per chip, `native_decide` only for the one ROM fact).
* The target is the generator theorem `∀ c, ChipText model impl c`, after which no per-chip
  discharge remains.
-/

namespace Family

/-- **The chip premise.** At configuration `c`, the object's step equals the model's, from every
world. -/
def ChipText {Config : Type} {World : Config → Type}
    (model impl : (c : Config) → Nat → World c → World c) (c : Config) : Prop :=
  ∀ i w, impl c i w = model c i w

end Family
