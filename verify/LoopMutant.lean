/-!
# Mutant verdicts

A `*_breaks` theorem pins the loop's value and the mutant's at one state. These lemmas add the
verdict the pins imply: the two differ. Each needs only the pins and `x ≠ y` on the literals.
-/

namespace PsyncLoop

/-- Two pins and distinct literals give the explicit failure `a ≠ b`. -/
theorem pins_ne {α} {a b x y : α} (h : a = x ∧ b = y) (hxy : x ≠ y) :
    a = x ∧ b = y ∧ a ≠ b :=
  ⟨h.1, h.2, fun e => hxy (h.1.symm.trans (e.trans h.2))⟩

/-- `pins_ne` after a premise conjunct (the guard fired, the invariant held, ...). -/
theorem pins_ne' {p : Prop} {α} {a b x y : α} (h : p ∧ a = x ∧ b = y) (hxy : x ≠ y) :
    p ∧ a = x ∧ b = y ∧ a ≠ b :=
  ⟨h.1, pins_ne h.2 hxy⟩

end PsyncLoop

/-- info: 'PsyncLoop.pins_ne' does not depend on any axioms -/
#guard_msgs in
#print axioms PsyncLoop.pins_ne
