import Family.Check
/-! Fixture: a clean lane. `#family_check` must pass and list it. -/
/-- The identity lane: spec, model and impl all leave the world unchanged. -/
def idLane : Family.Lane where
  Config := Unit
  World := fun _ => Nat
  spec := fun _ _ w => w
  model := fun _ _ w => w
  impl := fun _ _ w => w
  step_ok := fun _ _ _ => rfl
  gen_ok := fun _ _ _ => rfl
/-- A lane family indexed by a bound, so the checker sees `∀ …, Lane` too. -/
def addLane (k : Nat) : Family.Lane where
  Config := Fin k
  World := fun _ => Nat
  spec := fun c _ w => w + c.val
  model := fun c _ w => c.val + w
  impl := fun c _ w => Nat.add c.val w
  step_ok := fun _ _ _ => Nat.add_comm _ _
  gen_ok := fun _ _ _ => rfl
#family_check [idLane, addLane]
/-- A `LaneInv`: a counter that agrees with the spec only on even states (its invariant). -/
def evenLane : Family.LaneInv where
  Config := Unit
  World := fun _ => Nat
  spec := fun _ _ w => w + 2
  model := fun _ _ w => if w % 2 = 0 then w + 2 else 0
  impl := fun _ _ w => if w % 2 = 0 then w + 2 else 0
  Init := fun _ w => w = 0
  Inv := fun _ _ w => w % 2 = 0
  init_inv := fun _ w h => by subst h; rfl
  keep := fun _ _ v h => by show (v + 2) % 2 = 0; omega
  step_ok := fun _ _ v h => by simp [h]
  gen_ok := fun _ _ _ _ => rfl
#family_check [idLane, addLane, evenLane, Family.Lane.toLaneInv]
