import Family.ChipText
/-! Test model: a counter; its "chip" adds `2^20 - 1048576` (zero, but only `native_decide` sees it fast). -/
def tModel : Unit → Nat → Nat → Nat := fun _ _ w => w + 1
def tImpl : Unit → Nat → Nat → Nat := fun _ _ w => w + 1 + (2 ^ 20 - 1048576)
/-- The lane takes the chip premise; standard axioms only.
object: a test chip (gen_ok: ChipText, discharged in FamilyTest.ChipText.Good) -/
def tLane (ct : ∀ c, Family.ChipText tModel tImpl c) : Family.Lane where
  Config := Unit
  World := fun _ => Nat
  spec := tModel
  model := tModel
  impl := tImpl
  step_ok := fun _ _ _ => rfl
  gen_ok := fun c i w => ct c i w
