import Family
import LoopMutant

/-!
# A cheap guard: compare a version stamp, not the recomputed prefix (P3, LoopGuard's scope gap)

`LoopGuard`'s guard recomputes `f i s` at use, which costs the read the prefetch was meant to hide.
Here the prefetch also records a **stamp** `σ s` (a version number, a footprint hash) of the state
it read. At use the guard compares stamps only: equal stamps keep the prefetched value; unequal
stamps discard it and recompute.

* `Honest σ f b`: every buffered value is the prefix's value on every state with the buffered stamp.
* `honest_of_prefetch`: a buffer filled by prefetching, `b i = (f i sₚ, σ sₚ)`, is honest when the
  stamp covers the read set (`Covers σ f`: equal stamps ⇒ equal prefixes).
* `stamp_eq_spec`, `stampLane`, `stamp_prefetch_correct`: from an honest buffer, the stamp-guarded
  loop = the loop as written. No `indep`; the buffer is never written, so `Honest` is kept.
* `blind_stamp_breaks` (mutant): a stamp blind to the location the prefix reads lets a stale
  prefetch through; the run differs from the spec's. `covering_stamp_ok`: the same loop with a
  covering stamp agrees.

Scope: a model. That a version counter covers the read set (every write to a read location bumps
it) is the premise `Covers`, assumed here; the emitted Rust is P5 (`gen_ok`), OPEN.
-/

namespace PsyncLoop

variable {Loc Val B S : Type} [DecidableEq S]

/-- The loop as written, on a world whose buffer also holds stamps. -/
def vspecStep (n : Nat) (f : Nat → (Loc → Val) → B) (g : Nat → B → (Loc → Val) → (Loc → Val))
    (i : Nat) (w : (Loc → Val) × (Nat → B × S)) : (Loc → Val) × (Nat → B × S) :=
  if i < n then (g i (f i w.1) w.1, w.2) else w

/-- Stamp-guarded use: keep the prefetched value iff its stamp equals the current state's. -/
def stampStep (n : Nat) (σ : (Loc → Val) → S) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (i : Nat) (w : (Loc → Val) × (Nat → B × S)) :
    (Loc → Val) × (Nat → B × S) :=
  if i < n then (g i (if (w.2 i).2 = σ w.1 then (w.2 i).1 else f i w.1) w.1, w.2) else w

def Covers (σ : (Loc → Val) → S) (f : Nat → (Loc → Val) → B) : Prop :=
  ∀ i s s', σ s = σ s' → f i s = f i s'

def Honest (σ : (Loc → Val) → S) (f : Nat → (Loc → Val) → B) (b : Nat → B × S) : Prop :=
  ∀ i s, (b i).2 = σ s → (b i).1 = f i s

omit [DecidableEq S] in
theorem honest_of_prefetch (σ : (Loc → Val) → S) (f : Nat → (Loc → Val) → B) (h : Covers σ f)
    (sp : Nat → Loc → Val) : Honest σ f (fun i => (f i (sp i), σ (sp i))) :=
  fun i s hs => h i (sp i) s hs

theorem stamp_eq_spec (n : Nat) (σ : (Loc → Val) → S) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (i : Nat) (w : (Loc → Val) × (Nat → B × S))
    (h : Honest σ f w.2) : stampStep n σ f g i w = vspecStep n f g i w := by
  simp only [stampStep, vspecStep]
  split
  · split
    · rename_i e; rw [h i w.1 e]
    · rfl
  · rfl

structure VCfg (Loc Val B S : Type) where
  n : Nat
  σ : (Loc → Val) → S
  f : Nat → (Loc → Val) → B
  g : Nat → B → (Loc → Val) → (Loc → Val)

def stampLane (Loc Val B S : Type) [DecidableEq S] : LaneInv where
  Config := VCfg Loc Val B S
  World _ := (Loc → Val) × (Nat → B × S)
  spec c := vspecStep c.n c.f c.g
  model c := stampStep c.n c.σ c.f c.g
  impl c := stampStep c.n c.σ c.f c.g
  Init c w := Honest c.σ c.f w.2
  Inv c _ w := Honest c.σ c.f w.2
  init_inv _ _ h := h
  keep c i w h := by simp only [vspecStep]; split <;> exact h
  step_ok c i w h := stamp_eq_spec c.n c.σ c.f c.g i w h
  gen_ok _ _ _ _ := rfl

/-- $$\mathrm{Honest}(b) \Rightarrow \mathrm{run}(\mathrm{stamp}_c, k, (s,b)) = \mathrm{run}(\mathrm{spec}_c, k, (s,b))$$ -/
theorem stamp_prefetch_correct (c : VCfg Loc Val B S) (k : Nat) (w : (Loc → Val) × (Nat → B × S))
    (h : Honest c.σ c.f w.2) : run (stampStep c.n c.σ c.f c.g) k w = run (vspecStep c.n c.f c.g) k w :=
  family_inv (stampLane Loc Val B S) c k w h

/-! ## The mutant: a stamp blind to the location the prefix reads

State `Bool → Nat`. Every item reads `s true` and writes `s true + 1` back, so item 1 reads what
item 0 wrote. Both items are prefetched at the start state `0`. -/

def vf : Nat → (Bool → Nat) → Nat := fun _ s => s true
def vg : Nat → Nat → (Bool → Nat) → (Bool → Nat) := fun _ v s b => if b then v + 1 else s b
def mw (σ : (Bool → Nat) → Nat) : (Bool → Nat) × (Nat → Nat × Nat) :=
  (fun _ => 0, fun i => (vf i (fun _ => 0), σ (fun _ => 0)))

/-- Blind stamp `s false`: unchanged by the writes, so the stale prefetch is kept at item 1. -/
theorem blind_stamp_breaks :
    (run (stampStep 2 (fun s => s false) vf vg) 2 (mw fun s => s false)).1 true = 1 ∧
    (run (vspecStep 2 vf vg) 2 (mw fun s => s false)).1 true = 2 ∧
    (run (stampStep 2 (fun s => s false) vf vg) 2 (mw fun s => s false)).1 true ≠
      (run (vspecStep 2 vf vg) 2 (mw fun s => s false)).1 true := by
  decide

/-- Covering stamp `s true`: the theorem applies, and item 1 sees item 0's write. -/
theorem covering_stamp_ok :
    (run (stampStep 2 (fun s => s true) vf vg) 2 (mw fun s => s true)).1 true = 2 := by
  have h : Honest (fun s : Bool → Nat => s true) vf (mw fun s => s true).2 :=
    honest_of_prefetch _ vf (fun _ _ _ e => e) (fun _ _ => 0)
  rw [stamp_prefetch_correct ⟨2, fun s => s true, vf, vg⟩ 2 _ h]
  decide

end PsyncLoop

#print axioms PsyncLoop.stamp_prefetch_correct
#print axioms PsyncLoop.blind_stamp_breaks
#print axioms PsyncLoop.covering_stamp_ok
