import LoopPipe

/-!
# The depth-one pipeline with a conflict guard (#1538)

`LoopGuard` and `LoopVersion` guard the all-at-entry buffer, checking at use. `LoopPipe` (#1534)
keeps its depth-one prefetch with no check and needs the static adjacent premise. This file
guards the depth-one prefetch instead. After `body i`, a run-time guard `clash i v s` decides
whether the prefetch `read (i+1)` taken before the body is kept, or discarded and issued again
on the new state.

* `GCfg`: no read or write sets. The guard's only obligation is `clash_sound`: if it reports no
  conflict, `body i` left the value of `read (i+1)` unchanged. Hardware calls this dynamic
  disambiguation: it compares the body's write addresses with the prefetch's read addresses.
* `gpipe_correct`: the guarded pipeline's state is the loop's state, for every loop and every
  sound guard. There is no adjacent premise.
* `ofPCfg`, `ofPCfg_step`: LoopPipe's static check is the guard that is constantly `false`.
  `adj` makes that guard sound, and the guarded step is then exactly `pipeStep`.
* `gpipe_mutant_ok`: LoopLane's mutant (`mf`/`mg`) breaks the unguarded pipeline
  (`pipe_needs_adj`). It is correct under the always-`true` guard, which discards every prefetch.
  `gpipe_mutant_fires`: the guard is needed there, because the kept prefetch would be stale.
* `upipe_silent_correct` (#1542): along a run where the guard never fires (`Silent`), the
  unguarded prefetch `uStep` equals the loop. The speculation stands unless the exit fires, as in
  Exits.lean. `mutant_not_silent`: the mutant's run is not silent.
* `upipe_checked_correct` (#1543): the same with the guard evaluated on the unguarded run itself
  (`SilentU`, via `silentU_silent`), which is what the hardware computes.

Scope: a model. That a hardware address comparator meets `clash_sound` is assumed. The emitted
code is P5 (`gen_ok`), which is still OPEN.
-/

namespace PsyncLoop.PipeGuard
open PsyncLoop PsyncLoop.Pipe

/-- A loop with a run-time conflict guard on its depth-one prefetch. -/
structure GCfg (Loc Val B : Type) where
  n : Nat
  f : Nat → (Loc → Val) → B
  g : Nat → B → (Loc → Val) → (Loc → Val)
  clash : Nat → B → (Loc → Val) → Bool
  clash_sound : ∀ i, i + 1 < n → ∀ v s, clash i v s = false → f (i + 1) (g i v s) = f (i + 1) s

variable {Loc Val B : Type}

/-- The next buffered value: the prefetch `f (i+1) s`, unless the guard fires on `body i`. -/
def next (c : GCfg Loc Val B) (i : Nat) (v : B) (s : Loc → Val) : B :=
  if c.clash i v s then c.f (i + 1) (c.g i v s) else c.f (i + 1) s

def gStep (c : GCfg Loc Val B) (i : Nat) (w : (Loc → Val) × (Nat → B)) :
    (Loc → Val) × (Nat → B) :=
  if i < c.n then (c.g i (w.2 i) w.1, upd w.2 (i + 1) (next c i (w.2 i) w.1)) else w

/-- The loop as written, with the same ghost buffer write. -/
def gSpec (c : GCfg Loc Val B) (i : Nat) (w : (Loc → Val) × (Nat → B)) :
    (Loc → Val) × (Nat → B) :=
  if i < c.n then (c.g i (c.f i w.1) w.1, upd w.2 (i + 1) (next c i (c.f i w.1) w.1)) else w

def gLane (Loc Val B : Type) : LaneInv where
  Config := GCfg Loc Val B
  World _ := (Loc → Val) × (Nat → B)
  spec := gSpec
  model := gStep
  impl := gStep
  Init c w := 0 < c.n → w.2 0 = c.f 0 w.1
  Inv c i w := i < c.n → w.2 i = c.f i w.1
  init_inv _ _ h := h
  keep c i w _ hi := by
    show (gSpec c i w).2 (i + 1) = c.f (i + 1) (gSpec c i w).1
    unfold gSpec
    rw [if_pos (by omega : i < c.n)]
    show upd w.2 (i + 1) (next c i (c.f i w.1) w.1) (i + 1) = c.f (i + 1) (c.g i (c.f i w.1) w.1)
    rw [upd_self]
    unfold next
    split
    · rfl
    · rename_i h; exact (c.clash_sound i hi _ _ (by simpa using h)).symm
  step_ok c i w h := by
    simp only [gSpec, gStep]
    split
    · rename_i hi; rw [h hi]
    · rfl
  gen_ok _ _ _ _ := rfl

/-- The ghost buffer never reaches the state. -/
theorem gSpec_fst (c : GCfg Loc Val B) (b : Nat → B) (k : Nat) (w : (Loc → Val) × (Nat → B)) :
    (run (gSpec c) k w).1 = (run (specStep c.n c.f c.g) k (w.1, b)).1 := by
  induction k with
  | zero => rfl
  | succ k ih =>
    show (gSpec c k (run (gSpec c) k w)).1 =
      (specStep c.n c.f c.g k (run (specStep c.n c.f c.g) k (w.1, b))).1
    generalize run (gSpec c) k w = x at ih ⊢
    generalize run (specStep c.n c.f c.g) k (w.1, b) = y at ih ⊢
    unfold gSpec specStep
    split
    · dsimp only; rw [ih]
    · exact ih

/-- **Guarded depth one.** Starting from the read issued before the loop, the guarded pipeline's
state equals the loop's state, for every sound guard and every number of steps. -/
theorem gpipe_correct (c : GCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B))
    (b : Nat → B) (h : 0 < c.n → w.2 0 = c.f 0 w.1) :
    (run (gStep c) k w).1 = (run (specStep c.n c.f c.g) k (w.1, b)).1 := by
  rw [show run (gStep c) k w = run (gSpec c) k w from family_inv (gLane Loc Val B) c k w h]
  exact gSpec_fst c b k w

/-- LoopPipe's static check is the guard that never fires. -/
def ofPCfg (c : PCfg Loc Val B) : GCfg Loc Val B where
  n := c.n
  f := c.f
  g := c.g
  clash _ _ _ := false
  clash_sound i hi v s _ :=
    c.f_dep (i + 1) _ _ fun l hr => c.g_frame i v s l fun hw => c.adj i hi l hw hr

theorem ofPCfg_step (c : PCfg Loc Val B) : gStep (ofPCfg c) = pipeStep c.n c.f c.g := by
  funext i w; simp [gStep, pipeStep, next, ofPCfg]

/-- LoopLane's mutant, with the guard that always fires. -/
def mutCfg : GCfg Nat Nat Nat where
  n := 2
  f := mf
  g := mg
  clash _ _ _ := true
  clash_sound _ _ _ _ h := Bool.noConfusion h

/-- At the location where `pipe_needs_adj` shows the unguarded pipeline differing from the loop,
the guarded pipeline agrees with it. -/
theorem gpipe_mutant_ok :
    (run (gStep mutCfg) 2 ((fun _ => 0), fun _ => 0)).1 2 =
      (run (specStep 2 mf mg) 2 ((fun _ => 0), fun _ => 0)).1 2 := by
  simp [run, gStep, specStep, next, mutCfg, mf, mg, upd]

/-- The guard is needed: after item 0's body, the prefetch for item 1 is stale. -/
theorem gpipe_mutant_fires :
    mf 1 (mg 0 (mf 0 fun _ => 0) fun _ => 0) ≠ mf 1 (fun _ => 0) := by
  simp [mf, mg]

/-! ## A silent guard: the speculation stands (#1542)

Exits.lean's reading of a guard: speculative work commits unless an exit fires. Here the
speculation is the unguarded depth-one prefetch `uStep`, which keeps every prefetch.
`uStep_silent`: along a run where the guard never fires, `uStep` and `gStep` agree.
`upipe_silent_correct`: so the unguarded pipeline equals the loop on such a run, with no
adjacent premise. -/

/-- The unguarded depth-one prefetch: every prefetch is kept. -/
def uStep (c : GCfg Loc Val B) (i : Nat) (w : (Loc → Val) × (Nat → B)) :
    (Loc → Val) × (Nat → B) :=
  if i < c.n then (c.g i (w.2 i) w.1, upd w.2 (i + 1) (c.f (i + 1) w.1)) else w

/-- The guard never fires on the first `k` steps of the guarded run. -/
def Silent (c : GCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B)) : Prop :=
  ∀ i, i < k → c.clash i ((run (gStep c) i w).2 i) (run (gStep c) i w).1 = false

theorem uStep_silent (c : GCfg Loc Val B) (w : (Loc → Val) × (Nat → B)) :
    ∀ k, Silent c k w → run (uStep c) k w = run (gStep c) k w
  | 0, _ => rfl
  | k + 1, h => by
    show uStep c k (run (uStep c) k w) = gStep c k (run (gStep c) k w)
    rw [uStep_silent c w k fun i hi => h i (by omega)]
    simp only [uStep, gStep, next, h k (by omega)]
    rfl

/-- **Silent guard.** If the guard never fires, the unguarded prefetch run equals the loop. -/
theorem upipe_silent_correct (c : GCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B))
    (b : Nat → B) (h0 : 0 < c.n → w.2 0 = c.f 0 w.1) (hs : Silent c k w) :
    (run (uStep c) k w).1 = (run (specStep c.n c.f c.g) k (w.1, b)).1 := by
  rw [uStep_silent c w k hs]; exact gpipe_correct c k w b h0

/-- On LoopLane's mutant the guard is not silent: it must fire at item 0. -/
theorem mutant_not_silent : ¬ Silent mutCfg 1 ((fun _ => 0), fun _ => 0) := by
  intro h; exact Bool.noConfusion (h 0 (by decide))

/-! ## The guard checked on the run actually executed (#1543)

`Silent` reads the guard along the guarded run, which an unguarded pipeline never computes. The
hardware evaluates `clash` on its own run, `uStep`. `silentU_silent`: that check suffices, since
the two runs agree until the first firing. -/

/-- The guard never fires on the first `k` steps of the unguarded run. -/
def SilentU (c : GCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B)) : Prop :=
  ∀ i, i < k → c.clash i ((run (uStep c) i w).2 i) (run (uStep c) i w).1 = false

theorem silentU_silent (c : GCfg Loc Val B) (w : (Loc → Val) × (Nat → B)) :
    ∀ k, SilentU c k w → Silent c k w
  | 0, _ => fun i hi => absurd hi (Nat.not_lt_zero i)
  | k + 1, h => by
    have ih := silentU_silent c w k fun i hi => h i (by omega)
    intro i hi
    by_cases hik : i < k
    · exact ih i hik
    · obtain rfl : i = k := by omega
      rw [← uStep_silent c w i ih]
      exact h i hi

/-- **Self-checked speculation.** If the guard, evaluated on the unguarded run itself, never
fires, that run equals the loop. -/
theorem upipe_checked_correct (c : GCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B))
    (b : Nat → B) (h0 : 0 < c.n → w.2 0 = c.f 0 w.1) (hs : SilentU c k w) :
    (run (uStep c) k w).1 = (run (specStep c.n c.f c.g) k (w.1, b)).1 :=
  upipe_silent_correct c k w b h0 (silentU_silent c w k hs)

/-- The mutant also fails the self-check at item 0. -/
theorem mutant_not_silentU : ¬ SilentU mutCfg 1 ((fun _ => 0), fun _ => 0) := by
  intro h; exact Bool.noConfusion (h 0 (by decide))

end PsyncLoop.PipeGuard

#print axioms PsyncLoop.PipeGuard.gpipe_correct
#print axioms PsyncLoop.PipeGuard.ofPCfg_step
#print axioms PsyncLoop.PipeGuard.gpipe_mutant_ok
#print axioms PsyncLoop.PipeGuard.gpipe_mutant_fires
#print axioms PsyncLoop.PipeGuard.uStep_silent
#print axioms PsyncLoop.PipeGuard.upipe_silent_correct
#print axioms PsyncLoop.PipeGuard.mutant_not_silent
#print axioms PsyncLoop.PipeGuard.silentU_silent
#print axioms PsyncLoop.PipeGuard.upipe_checked_correct
#print axioms PsyncLoop.PipeGuard.mutant_not_silentU
