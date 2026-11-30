import Family.Check
/-! Fixture: a lane with `sorry`. `#family_check` must fail. -/
def badLane : Family.Lane where
  Config := Unit
  World := fun _ => Nat
  spec := fun _ _ w => w
  model := fun _ _ w => w + 1
  impl := fun _ _ w => w + 1
  step_ok := sorry
  gen_ok := fun _ _ _ => rfl
#family_check
