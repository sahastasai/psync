import Family
/-!
  FamilyAbs.lean: the family theorem up to an abstraction, on reachable states. Core Lean 4.
  Gargi, 2026-11-29 (GOALS §1 "Correct, per unit kind"; Mason's §4 question 4).
  Packaged from `ideas/lean/FamilyAbs.lean`, unchanged inside `namespace Family`: with
  `open Family`, the names `FamilyAbs.LaneA`, `FamilyAbs.family_abs` read as before.

  `LaneInv` (Family.lean) lets steps agree only under an invariant, but spec, model and impl
  still share one world and must be *equal* there. A unit whose model represents the spec's
  state differently (the scalar ring's lazily reduced accumulator: ≡ mod ℓ, not equal) fails
  that at every world. `LaneA` gives the model and object their own world `MWorld`, an
  abstraction `abs` to the spec's world, and the invariant on `MWorld`.
  `LaneInv` is the case `abs = id` (`LaneA.ofLaneInv`, `family_inv_of_abs`), so this is
  the same family, not a second one.
-/
namespace Family
namespace FamilyAbs

structure LaneA where
  Config : Type
  World : Config → Type
  MWorld : Config → Type
  abs : (c : Config) → MWorld c → World c
  spec : (c : Config) → Nat → World c → World c
  model : (c : Config) → Nat → MWorld c → MWorld c
  impl : (c : Config) → Nat → MWorld c → MWorld c
  Init : (c : Config) → MWorld c → Prop
  Inv : (c : Config) → Nat → MWorld c → Prop
  init_inv : ∀ c w, Init c w → Inv c 0 w
  /-- adhiyajña: on reachable states the model's step maps by `abs` to the spec's step and
  keeps the invariant. At every configuration. -/
  step_ok : ∀ c i v, Inv c i v →
    abs c (model c i v) = spec c i (abs c v) ∧ Inv c (i + 1) (model c i v)
  /-- adhidaiva: on reachable states the object's step is the model's. -/
  gen_ok : ∀ c i v, Inv c i v → impl c i v = model c i v

theorem family_abs_aux (L : LaneA) (c : L.Config) (w : L.MWorld c) (h : L.Inv c 0 w) :
    ∀ n, L.Inv c n (run (L.impl c) n w) ∧
      L.abs c (run (L.impl c) n w) = run (L.spec c) n (L.abs c w)
  | 0 => ⟨h, rfl⟩
  | n + 1 => by
      obtain ⟨hi, ha⟩ := family_abs_aux L c w h n
      show L.Inv c (n + 1) (L.impl c n _) ∧ L.abs c (L.impl c n _) = L.spec c n _
      rw [L.gen_ok c n _ hi]
      obtain ⟨h1, h2⟩ := L.step_ok c n _ hi
      exact ⟨h2, by rw [h1, ha]⟩

/-- The family theorem up to `abs`: from every initial world, at every configuration, the
object's whole run abstracts to the spec's whole run. -/
theorem family_abs (L : LaneA) (c : L.Config) (n : Nat) (w : L.MWorld c) (h : L.Init c w) :
    L.abs c (run (L.impl c) n w) = run (L.spec c) n (L.abs c w) :=
  (family_abs_aux L c w (L.init_inv c w h) n).2

/-- Every `LaneInv` is a `LaneA` with the identity abstraction. The model keeps `Inv`
because it equals the spec there and the spec keeps it. -/
def LaneA.ofLaneInv (L : LaneInv) : LaneA where
  Config := L.Config
  World := L.World
  MWorld := L.World
  abs := fun _ w => w
  spec := L.spec
  model := L.model
  impl := L.impl
  Init := L.Init
  Inv := L.Inv
  init_inv := L.init_inv
  step_ok := fun c i v h => by
    rw [L.step_ok c i v h]; exact ⟨rfl, L.keep c i v h⟩
  gen_ok := L.gen_ok

/-- `family_inv` is the identity case of `family_abs`. -/
theorem family_inv_of_abs (L : LaneInv) (c : L.Config) (n : Nat) (w : L.World c)
    (h : L.Init c w) : run (L.impl c) n w = run (L.spec c) n w :=
  family_abs (LaneA.ofLaneInv L) c n w h

end FamilyAbs
end Family
