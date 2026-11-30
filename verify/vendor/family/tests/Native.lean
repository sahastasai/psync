import Family.Check
/-! Fixture: a lane using `native_decide` (`Lean.ofReduceBool`). `#family_check` must fail. -/
theorem big : 2 ^ 20 = 1048576 := by native_decide
def nativeLane : Family.Lane where
  Config := Unit
  World := fun _ => Nat
  spec := fun _ _ w => w
  model := fun _ _ w => w + (2 ^ 20 - 1048576)
  impl := fun _ _ w => w + (2 ^ 20 - 1048576)
  step_ok := fun _ _ w => by show w + (2 ^ 20 - 1048576) = w; rw [big, Nat.sub_self, Nat.add_zero]
  gen_ok := fun _ _ _ => rfl
#family_check
