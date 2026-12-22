import LoopPipe

/-!
# The guarded issue: no read past the loop (#1563)

`LoopPipe.pipeStep` issues `f (i+1)` at every `i < n`, so its last step reads `f n`, past the
loop (its stated scope limit). `issueStep` issues only when `i + 1 < n`. The two runs keep the
same state and agree on every buffer slot below `n` (`issue_run_agree`), so `issue_correct`
inherits `pipe_correct` with no premise about `f n`.
-/

namespace PsyncLoop.Pipe
open PsyncLoop

variable {Loc Val B : Type}

/-- Depth one, with the issue guarded: no item past the loop is read. -/
def issueStep (n : Nat) (f : Nat → (Loc → Val) → B) (g : Nat → B → (Loc → Val) → (Loc → Val))
    (i : Nat) (w : (Loc → Val) × (Nat → B)) : (Loc → Val) × (Nat → B) :=
  if i < n then (g i (w.2 i) w.1, if i + 1 < n then upd w.2 (i + 1) (f (i + 1) w.1) else w.2)
  else w

/-- Same state, same buffer below `n`. -/
def Agree (n : Nat) (w v : (Loc → Val) × (Nat → B)) : Prop :=
  w.1 = v.1 ∧ ∀ j, j < n → w.2 j = v.2 j

theorem issue_step_agree (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (i : Nat) (w v : (Loc → Val) × (Nat → B))
    (h : Agree n w v) : Agree n (issueStep n f g i w) (pipeStep n f g i v) := by
  obtain ⟨h1, h2⟩ := h
  unfold issueStep pipeStep
  by_cases hi : i < n
  · simp only [if_pos hi]
    refine ⟨by rw [h1, h2 i hi], fun j hj => ?_⟩
    by_cases hn : i + 1 < n
    · simp only [if_pos hn, upd, h1]; split
      · rfl
      · exact h2 j hj
    · simp only [if_neg hn, upd]
      rw [if_neg (by omega)]; exact h2 j hj
  · simp only [if_neg hi]; exact ⟨h1, h2⟩

theorem issue_run_agree (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (k : Nat) (w : (Loc → Val) × (Nat → B)) :
    Agree n (run (issueStep n f g) k w) (run (pipeStep n f g) k w) := by
  induction k with
  | zero => exact ⟨rfl, fun _ _ => rfl⟩
  | succ k ih => exact issue_step_agree n f g k _ _ ih

/-- **Guarded depth one.** The guarded pipeline's state is the loop's state. -/
theorem issue_correct (c : PCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B))
    (b : Nat → B) (h : 0 < c.n → w.2 0 = c.f 0 w.1) :
    (run (issueStep c.n c.f c.g) k w).1 = (run (specStep c.n c.f c.g) k (w.1, b)).1 := by
  rw [(issue_run_agree c.n c.f c.g k w).1]; exact pipe_correct c k w b h

/-- The guard is needed for the claim: the unguarded last step writes slot `n`, the guarded one
does not (here `n = 1`, `f` constant 7). -/
example : (pipeStep 1 (fun _ (_ : Nat → Nat) => 7) (fun _ _ s => s) 0 (fun _ => 0, fun _ => 0)).2 1 = 7 ∧
    (issueStep 1 (fun _ (_ : Nat → Nat) => 7) (fun _ _ s => s) 0 (fun _ => 0, fun _ => 0)).2 1 = 0 := by
  decide

end PsyncLoop.Pipe

#print axioms PsyncLoop.Pipe.issue_run_agree
#print axioms PsyncLoop.Pipe.issue_correct
