import LoopLane

/-!
# A prefetch as a speculation, kept only if a guard agrees (P3, BRIEF item 4)

`LoopLane` uses the prefetched value `b i` unconditionally. That is correct only under the
macro's rule `indep`: no rest writes what a later prefix reads (`lane_needs_indep` is the mutant).

Here the prefetch is a **speculation**. At use, a guard recomputes the prefix on the current state
and compares: if it agrees, the prefetched value is used; if not, the speculation is discarded and
the recomputed value is used instead. The disagreement is the guard's *exit* to the slow path, in
the sense of Exits.lean: an outcome checked at use, not assumed.

* `guard_eq_spec`: the guarded step is the spec's step, for **every** loop and every buffer. No
  `indep`, no `Prefetched`. The guard alone makes speculation safe.
* `guardedLane`, `guarded_prefetch_correct`: the same fact as a `LaneInv` whose `Init` and `Inv` are `True`.
* `guard_agrees`: under `LoopLane`'s invariant (which `indep` keeps) the guard never fires, so the
  guarded step is psync's unguarded `modelStep`: the guard costs a check, never a re-read.
* `guard_fires_on_mutant`: on `lane_needs_indep`'s mutant the guard does fire at item 1, and the
  guarded run still equals the spec's, where the unguarded model's run does not.
* `guard_silent_model` (Exits-style replay): run the unguarded rewrite, record at each item whether
  the guard `fires`; if no recorded exit fires, the unguarded run = the spec's. No `indep`.
  `mutant_fires`: on the mutant the recorded exit fires at item 1.
* `indep_silent`, `indep_via_guard`: on loops the macro accepts (`indep`, prefetched start) the
  recorded guard never fires at any item `< n`, so the guard certificate is implied by the static
  rule: it accepts every loop the macro accepts, and also loops (the mutant's guarded run) it rejects.

Scope: a model. A real guard must recompute `f i s`, which costs the read that the prefetch was
meant to hide; it pays only if comparison is cheaper (e.g. a version number or the read set's
footprint). That the emitted Rust runs this is P5 (`gen_ok`), OPEN.
-/

namespace PsyncLoop

variable {Loc Val B : Type} [DecidableEq B]

/-- Guarded use: keep the prefetched value only if it agrees with the prefix on the current state. -/
def guardStep (n : Nat) (f : Nat → (Loc → Val) → B) (g : Nat → B → (Loc → Val) → (Loc → Val))
    (i : Nat) (w : (Loc → Val) × (Nat → B)) : (Loc → Val) × (Nat → B) :=
  if i < n then (g i (if w.2 i = f i w.1 then w.2 i else f i w.1) w.1, w.2) else w

/-- $$\mathrm{guardStep}_i(w) = \mathrm{specStep}_i(w)$$ for every loop and buffer. -/
theorem guard_eq_spec (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (i : Nat) (w : (Loc → Val) × (Nat → B)) :
    guardStep n f g i w = specStep n f g i w := by
  simp only [guardStep, specStep]
  split
  · split
    · rename_i h; rw [h]
    · rfl
  · rfl

/-- A loop under the guard: no footprints, no `indep`. -/
structure GCfg (Loc Val B : Type) where
  n : Nat
  f : Nat → (Loc → Val) → B
  g : Nat → B → (Loc → Val) → (Loc → Val)

/-- The guarded loop as a family lane: nothing to assume, nothing to keep. -/
def guardedLane (Loc Val B : Type) [DecidableEq B] : LaneInv where
  Config := GCfg Loc Val B
  World _ := (Loc → Val) × (Nat → B)
  spec c := specStep c.n c.f c.g
  model c := guardStep c.n c.f c.g
  impl c := guardStep c.n c.f c.g
  Init _ _ := True
  Inv _ _ _ := True
  init_inv _ _ _ := trivial
  keep _ _ _ _ := trivial
  step_ok c i w _ := guard_eq_spec c.n c.f c.g i w
  gen_ok _ _ _ _ := rfl

/-- $$\mathrm{run}(\mathrm{guard}_c, k, w) = \mathrm{run}(\mathrm{spec}_c, k, w)$$ from **any** buffer,
for any loop, including ones that break `indep`. -/
theorem guarded_prefetch_correct (c : GCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B)) :
    run (guardStep c.n c.f c.g) k w = run (specStep c.n c.f c.g) k w :=
  family_inv (guardedLane Loc Val B) c k w trivial

/-- Under `LoopLane`'s invariant at item `i`, the guard agrees: the guarded step is psync's
unguarded `modelStep`. -/
theorem guard_agrees (c : Cfg Loc Val B) (i : Nat) (w : (Loc → Val) × (Nat → B))
    (h : ∀ j, i ≤ j → j < c.n → w.2 j = c.f j w.1) :
    guardStep c.n c.f c.g i w = modelStep c.n c.g i w := by
  simp only [guardStep, modelStep]
  split
  · rename_i hi; rw [if_pos (h i (Nat.le_refl i) hi)]
  · rfl

/-- On the mutant of `lane_needs_indep`: after item 0 the guard disagrees at item 1 (it fires),
yet the guarded run equals the spec's, while the unguarded model's run does not. -/
theorem guard_fires_on_mutant :
    let w0 : (Nat → Nat) × (Nat → Nat) := ((fun _ => 0), fun _ => 0)
    let w1 := guardStep 2 mf mg 0 w0
    w1.2 1 ≠ mf 1 w1.1 ∧
      run (guardStep 2 mf mg) 2 w0 = run (specStep 2 mf mg) 2 w0 ∧
      (run (modelStep 2 mg) 2 w0).1 2 ≠ (run (specStep 2 mf mg) 2 w0).1 2 := by
  exact ⟨by simp [guardStep, mf, mg], guarded_prefetch_correct ⟨2, mf, mg⟩ 2 _, lane_needs_indep.2⟩

/-- The guard's exit at item `i`: the prefetched value disagrees with the prefix on the current state. -/
def fires (f : Nat → (Loc → Val) → B) (i : Nat) (w : (Loc → Val) × (Nat → B)) : Prop :=
  w.2 i ≠ f i w.1

/-- One step: if the guard does not fire, the guarded step is the unguarded `modelStep`. -/
theorem guard_silent_step (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (i : Nat) (w : (Loc → Val) × (Nat → B))
    (h : ¬ fires f i w) : guardStep n f g i w = modelStep n g i w := by
  simp only [fires, Classical.not_not] at h
  simp only [guardStep, modelStep, if_pos h]

/-- **Exits-style replay for loops.** Run psync's unguarded rewrite and record, at each item, whether
the guard would fire. If no recorded exit fires along the run, the unguarded run equals the loop as
written. No `indep`, no `Prefetched`: the recorded check alone certifies the speculation. -/
theorem guard_silent_model (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (k : Nat) (w : (Loc → Val) × (Nat → B))
    (h : ∀ i, i < k → ¬ fires f i (run (modelStep n g) i w)) :
    run (modelStep n g) k w = run (specStep n f g) k w := by
  have hg : run (modelStep n g) k w = run (guardStep n f g) k w := by
    induction k with
    | zero => rfl
    | succ k ih =>
      have ih' := ih (fun i hi => h i (Nat.lt_succ_of_lt hi))
      show modelStep n g k (run (modelStep n g) k w) = guardStep n f g k (run (guardStep n f g) k w)
      rw [← ih', guard_silent_step n f g k _ (h k (Nat.lt_succ_self k))]
  rw [hg]; exact guarded_prefetch_correct ⟨n, f, g⟩ k w

/-- The check is not vacuous: on `lane_needs_indep`'s mutant the recorded exit fires at item 1
of the unguarded run (so `guard_silent_model` does not apply, and indeed the runs differ). -/
theorem mutant_fires : fires mf 1 (run (modelStep 2 mg) 1 ((fun _ => 0), fun _ => 0)) := by
  simp [fires, run, modelStep, mf, mg]

omit [DecidableEq B] in
/-- Along the loop as written, `LoopLane`'s invariant holds at every item: `indep` keeps it. -/
theorem spec_inv (c : Cfg Loc Val B) (w : (Loc → Val) × (Nat → B)) (h : Prefetched c.n c.f w) :
    ∀ i, (lane Loc Val B).Inv c i (run (specStep c.n c.f c.g) i w)
  | 0 => (lane Loc Val B).init_inv c w h
  | i + 1 => (lane Loc Val B).keep c i _ (spec_inv c w h i)

omit [DecidableEq B] in
/-- **The static rule implies the dynamic check.** For a loop the macro accepts (`indep`), started
from a prefetched buffer, the recorded guard never fires at any item `i < n` along the unguarded
run. So `guard_silent_model`'s hypothesis is discharged by `indep` for `k ≤ n`: the guard is a
strictly weaker certificate than the macro's footprint rule, never a stronger one. -/
theorem indep_silent (c : Cfg Loc Val B) (w : (Loc → Val) × (Nat → B)) (h : Prefetched c.n c.f w)
    (i : Nat) (hi : i < c.n) : ¬ fires c.f i (run (modelStep c.n c.g) i w) := by
  rw [loop_prefetch_correct c i w h]
  intro hf; exact hf (spec_inv c w h i i (Nat.le_refl i) hi)

/-- The two certificates agree on accepted loops: `indep` discharges `guard_silent_model` for
every `k ≤ n`, giving `loop_prefetch_correct` back through the guard. -/
theorem indep_via_guard (c : Cfg Loc Val B) (w : (Loc → Val) × (Nat → B)) (h : Prefetched c.n c.f w)
    (k : Nat) (hk : k ≤ c.n) :
    run (modelStep c.n c.g) k w = run (specStep c.n c.f c.g) k w :=
  guard_silent_model c.n c.f c.g k w fun i hi => indep_silent c w h i (Nat.lt_of_lt_of_le hi hk)

end PsyncLoop

#print axioms PsyncLoop.guarded_prefetch_correct
#print axioms PsyncLoop.guard_agrees
#print axioms PsyncLoop.guard_fires_on_mutant
#print axioms PsyncLoop.guard_silent_model
#print axioms PsyncLoop.mutant_fires
#print axioms PsyncLoop.indep_silent
#print axioms PsyncLoop.indep_via_guard
