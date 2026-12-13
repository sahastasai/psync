import LoopPipeGuard
import Exits

/-!
# The pipeline guard is an exit (#1545)

Exits.lean commits a speculation when the replayed exit slots record no exit
(`seqX_of_firstExit_none`, the core of `exits_commit`). LoopPipeGuard commits the unguarded
depth-one prefetch when its guard never fires (`upipe_checked_correct`). This file shows these
are one rule: each pipeline iteration `i` is an `XOp` whose exit is `clash i`.

* `iterX c i`: iteration `i` as an `XOp` over a single location holding the pipeline's world.
  Its operation is `uStep c i`; its exit is `some i` when the guard fires.
* `pipeX_runAll`: the operations of the first `k` iterations run to `run (uStep c) k`.
* `pipeX_silentU`: a silent replay (`firstExit (outcomes …) = none`) is `SilentU`.
* `pipe_exits_commit`: on a silent replay, Exits' sequential execution with exits is the
  pipeline's run, with no exit, and its state is the loop's.
* `mutant_exits`: on LoopLane's mutant the replay records the exit at item 0.

Why `exits_commit` itself is not instantiated: its slots are separate locations of one
`State Loc Val`, and its reorderings (`hL`) need disjoint footprints. The pipeline's iterations
form one chain through the prefetch buffer, so the only allowed order is program order, and the
slot side adds nothing beyond `seqX_of_firstExit_none`, which this file uses directly.
-/

namespace PsyncLoop.PipeExit
open PsyncLoop PsyncLoop.Pipe PsyncLoop.PipeGuard Psync

variable {Loc Val B : Type}

abbrev PW (Loc Val B : Type) := (Loc → Val) × (Nat → B)

/-- Iteration `i` of the unguarded pipeline, its guard as the exit. -/
def iterX (c : GCfg Loc Val B) (i : Nat) : XOp Unit (PW Loc Val B) Nat where
  op := { run := fun s _ => uStep c i (s ())
          R := fun _ => True
          W := fun _ => True
          frame := fun _ _ h => absurd trivial h
          local_dep := fun s s' h _ _ => by simp only [h () trivial] }
  exit s := if c.clash i ((s ()).2 i) (s ()).1 then some i else none
  exit_dep s s' h := by simp only [h () trivial]

/-- The first `k` iterations, in program order. -/
def pipeX (c : GCfg Loc Val B) : Nat → List (XOp Unit (PW Loc Val B) Nat)
  | 0 => []
  | k + 1 => pipeX c k ++ [iterX c k]

theorem pipeX_runAll (c : GCfg Loc Val B) (w : PW Loc Val B) :
    ∀ k, runAll ((pipeX c k).map XOp.op) (fun _ => w) () = run (uStep c) k w
  | 0 => rfl
  | k + 1 => by
    simp only [pipeX, List.map_append, runAll_append, List.map_cons, List.map_nil, runAll]
    exact congrArg (uStep c k) (pipeX_runAll c w k)

theorem firstExit_append_none {E : Type} (a b : List (Option E))
    (h : firstExit (a ++ b) = none) : firstExit a = none ∧ firstExit b = none := by
  induction a with
  | nil => exact ⟨rfl, h⟩
  | cons o a ih =>
    cases o with
    | some e => simp [firstExit] at h
    | none => exact ih h

/-- A silent replay of the iterations' exits is `SilentU`. -/
theorem pipeX_silentU (c : GCfg Loc Val B) (w : PW Loc Val B) :
    ∀ k, firstExit (outcomes (pipeX c k) (fun _ => w)) = none → SilentU c k w
  | 0, _ => fun i hi => absurd hi (Nat.not_lt_zero i)
  | k + 1, h => by
    rw [pipeX, outcomes_append] at h
    obtain ⟨h1, h2⟩ := firstExit_append_none _ _ h
    intro i hi
    by_cases hik : i < k
    · exact pipeX_silentU c w k h1 i hik
    · obtain rfl : i = k := by omega
      simp only [outcomes, iterX, pipeX_runAll] at h2
      cases hc : c.clash i ((run (uStep c) i w).2 i) (run (uStep c) i w).1 with
      | false => rfl
      | true => simp [hc, firstExit] at h2

/-- **The guard as exit.** If the replayed exits of the first `k` iterations are silent,
sequential execution with exits is the unguarded pipeline's run with no exit (Exits.lean), and
that run's state is the loop's (LoopPipeGuard). -/
theorem pipe_exits_commit (c : GCfg Loc Val B) (k : Nat) (w : PW Loc Val B) (b : Nat → B)
    (h0 : 0 < c.n → w.2 0 = c.f 0 w.1)
    (hnone : firstExit (outcomes (pipeX c k) (fun _ => w)) = none) :
    (seqX (pipeX c k) (fun _ => w)).2 = none ∧
      ((seqX (pipeX c k) (fun _ => w)).1 ()).1 = (run (specStep c.n c.f c.g) k (w.1, b)).1 := by
  rw [seqX_of_firstExit_none _ _ hnone]
  exact ⟨rfl, (congrArg Prod.fst (pipeX_runAll c w k)).trans
    (upipe_checked_correct c k w b h0 (pipeX_silentU c w k hnone))⟩

/-- On LoopLane's mutant the replay records the exit at item 0. -/
theorem mutant_exits : firstExit (outcomes (pipeX mutCfg 1) (fun _ => ((fun _ => 0), fun _ => 0)))
    = some 0 := by
  simp [pipeX, iterX, outcomes, firstExit, mutCfg]

end PsyncLoop.PipeExit

#print axioms PsyncLoop.PipeExit.pipeX_runAll
#print axioms PsyncLoop.PipeExit.pipeX_silentU
#print axioms PsyncLoop.PipeExit.pipe_exits_commit
#print axioms PsyncLoop.PipeExit.mutant_exits
