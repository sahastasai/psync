import FamilyTest.Model
/-! A per-chip discharge using `native_decide` (`Lean.ofReduceBool`): allowed here (D135). -/
theorem big : 2 ^ 20 = 1048576 := by native_decide
theorem good (c : Unit) : Family.ChipText tModel tImpl c := fun _ w => by
  show w + 1 + (2 ^ 20 - 1048576) = w + 1; rw [big, Nat.sub_self, Nat.add_zero]
