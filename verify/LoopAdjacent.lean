import LoopLane

/-!
# The BRIEF's adjacent premise is too weak for the all-ahead prefetch (#1529)

BRIEF_PANINI states the loop rule as `∀ i, writes (body i) ∩ reads (i+1) = ∅`: right for a
depth-1 pipeline (`read (i+1)` issued just before `body i`). psync's prefix level prefetches
*every* item first (`Prefetched`), so `Cfg.indep` needs every later item: `∀ i < j`.
Mutant: three items. Item 0 writes location 0; item 2's prefix reads it; item 1 touches neither.
Every `Cfg` field holds except `indep`, the adjacent premise holds, and the runs differ.
-/

namespace PsyncLoop.Adjacent
open PsyncLoop

def aR (i l : Nat) : Prop := i = 2 ∧ l = 0
def aW (i l : Nat) : Prop := (i = 0 ∧ l = 0) ∨ l = i + 1
/-- Prefix: item 2 reads location 0. -/
def af (i : Nat) (s : Nat → Nat) : Nat := if i = 2 then s 0 else 0
/-- Rest: item 0 sets location 0; every item stores its value at `i + 1`. -/
def ag (i v : Nat) (s : Nat → Nat) (l : Nat) : Nat :=
  if i = 0 ∧ l = 0 then 1 else if l = i + 1 then v else s l

theorem af_dep : ∀ i s s', (∀ l, aR i l → s l = s' l) → af i s = af i s' := by
  intro i s s' h; unfold af; split
  · exact h 0 ⟨‹_›, rfl⟩
  · rfl

theorem ag_frame : ∀ i v s l, ¬ aW i l → ag i v s l = s l := by
  intro i v s l h; unfold ag; split
  · exact absurd (Or.inl ‹_›) h
  · split
    · exact absurd (Or.inr ‹_›) h
    · rfl

/-- $$(\forall i,\ W_i \cap R_{i+1} = \emptyset) \wedge \neg\mathrm{indep} \wedge \mathrm{Prefetched}(w_0)
\wedge \mathrm{run}(\mathrm{model}, 3, w_0) \ne \mathrm{run}(\mathrm{spec}, 3, w_0)$$ -/
theorem adjacent_not_enough :
    (∀ i l, i + 1 < 3 → aW i l → ¬ aR (i + 1) l) ∧
      ¬ (∀ i j, i < j → j < 3 → ∀ l, aW i l → ¬ aR j l) ∧
      Prefetched 3 af ((fun _ => 0), fun _ => 0) ∧
      (run (modelStep 3 ag) 3 ((fun _ => 0), fun _ => 0)).1 3 ≠
        (run (specStep 3 af ag) 3 ((fun _ => 0), fun _ => 0)).1 3 := by
  refine ⟨?_, ?_, fun j _ => by simp [af], ?_⟩
  · rintro i l _ (⟨_, _⟩ | _) ⟨_, _⟩ <;> omega
  · intro h; exact h 0 2 (by omega) (by omega) 0 (Or.inl ⟨rfl, rfl⟩) ⟨rfl, rfl⟩
  · simp [run, modelStep, specStep, af, ag]

end PsyncLoop.Adjacent

#print axioms PsyncLoop.Adjacent.adjacent_not_enough
