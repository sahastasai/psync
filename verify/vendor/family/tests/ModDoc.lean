import Family.Check
/-! Fixture: the object line is in the module docstring, not the lane's.

object: a module-level object line (fixture) -/
def modLane : Family.Lane where
  Config := Unit
  World := fun _ => Nat
  spec := fun _ _ w => w
  model := fun _ _ w => w
  impl := fun _ _ w => w
  step_ok := fun _ _ _ => rfl
  gen_ok := fun _ _ _ => rfl
#family_check [modLane]
