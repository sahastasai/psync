import Loops

/-!
# LoopPerm: any completion order of the prefixes is an interleaving (P3 bridge)

`LoopSlots.lean` shows that `join_all_bounded` fills slot `j` with the output of input `j`,
whatever order the futures complete in. `Loops.prefetch_correct` shows that any `InterleaveAll`
of the single-prefix chains `[p 0], …, [p (n-1)]`, followed by the rests in item order, gives the
sequential loop's state. This file joins the two shapes: an order of completions is a
permutation of `upTo p n`, and every permutation of `upTo p n` is such an interleaving
(`interleaveAll_of_perm`). So `prefetch_correct_perm` states `prefetch_correct` for any
completion order directly.

**Scope.** Model only. That the runtime's completions form a permutation of the admitted items
is the content of `LoopSlots` (each admitted slot is completed once); nothing here connects the
model to `src/graph_rt.rs` (`gen_ok`/P5 stays OPEN).

    lake build PsyncVerify
-/

namespace Psync

variable {Loc Val : Type}

/-- Inserting `x` anywhere in `m₁ ++ m₂` is an interleaving of `[x]` with `m₁ ++ m₂`. -/
theorem interleave_single (x : Op Loc Val) (m₁ m₂ : List (Op Loc Val)) :
    Interleave [x] (m₁ ++ m₂) (m₁ ++ x :: m₂) := by
  induction m₁ with
  | nil => exact Interleave.left (interleave_right_all m₂)
  | cons y m₁ ih => exact Interleave.right ih
where
  interleave_right_all : ∀ m : List (Op Loc Val), Interleave [] m m
    | [] => Interleave.nil
    | y :: m => Interleave.right (interleave_right_all m)

/-- $$m \sim l \implies m \in \textstyle\Vert_{x \in l}\, [x]$$
Every permutation of `l` interleaves the single-op chains of `l`. -/
theorem interleaveAll_of_perm {l m : List (Op Loc Val)} (h : l.Perm m) :
    InterleaveAll (l.map (fun x => [x])) m := by
  induction l generalizing m with
  | nil => rw [List.nil_perm.mp h]; exact InterleaveAll.nil
  | cons x l ih =>
    have hx : x ∈ m := h.subset (List.mem_cons_self ..)
    obtain ⟨m₁, m₂, rfl⟩ := List.append_of_mem hx
    have hl : l.Perm (m₁ ++ m₂) := (List.perm_middle.symm.trans h.symm).symm.cons_inv
    exact InterleaveAll.cons (ih hl) (interleave_single x m₁ m₂)

/-- The single-prefix chains are `upTo` split into singletons. -/
theorem chains_eq_map (p : Nat → Op Loc Val) (n : Nat) :
    chains p n = (upTo p n).map (fun x => [x]) := by
  induction n with
  | zero => rfl
  | succ n ih => simp [chains, upTo, ih]

/-- `prefetch_correct` for any completion order: if the prefixes complete in any order `m` (a
permutation of `p 0, …, p (n-1)`) and then the rests run in item order, the state is the
sequential loop's state, under the same independence hypotheses. -/
theorem prefetch_correct_perm (p r : Nat → Op Loc Val) (n : Nat)
    (hp : ∀ i j, i < j → j < n → Independent (p i) (p j))
    (h : ∀ i j, i < j → j < n → Independent (r i) (p j))
    {m : List (Op Loc Val)} (hm : (upTo p n).Perm m) (s : State Loc Val) :
    runAll (m ++ upTo r n) s = runAll (seqLoop p r n) s :=
  prefetch_correct p r n hp h (chains_eq_map p n ▸ interleaveAll_of_perm hm) s

/-! ## Witness: the independence hypotheses hold for a real loop

`prefetch_correct_perm` is not vacuous. Take `Loc = Val = Nat`, input `i` at `3i+1`, slot `i` at
`3i+2`, accumulator at `0`. The prefix `p i` copies input `i` into slot `i`; the rest `r i` adds
slot `i` to the accumulator. Every prefix changes the state, every rest reads what its own prefix
wrote, and both hypotheses hold for every `n` (`witness_indep`). -/

/-- Prefix `i`: copy input `i` (at `3i+1`) into slot `i` (at `3i+2`). -/
def wPre (i : Nat) : Op Nat Nat where
  run s l := if l = 3 * i + 2 then s (3 * i + 1) else s l
  R l := l = 3 * i + 1
  W l := l = 3 * i + 2
  frame s l h := by simp [h]
  local_dep s s' h l hw := by
    subst hw; simp only [if_pos rfl]; exact h _ rfl

/-- Rest `i`: add slot `i` to the accumulator at `0`. -/
def wRest (i : Nat) : Op Nat Nat where
  run s l := if l = 0 then s 0 + s (3 * i + 2) else s l
  R l := l = 0 ∨ l = 3 * i + 2
  W l := l = 0
  frame s l h := by simp [h]
  local_dep s s' h l hw := by
    subst hw; simp only [if_pos rfl]
    rw [h 0 (Or.inl rfl), h _ (Or.inr rfl)]

/-- Both hypotheses of `prefetch_correct_perm` hold for the witness loop, for every `n`. -/
theorem witness_indep (n : Nat) :
    (∀ i j, i < j → j < n → Independent (wPre i) (wPre j)) ∧
    (∀ i j, i < j → j < n → Independent (wRest i) (wPre j)) := by
  refine ⟨fun i j hij _ => ⟨?_, ?_⟩, fun i j hij _ => ⟨?_, ?_⟩⟩ <;>
    intro l hl <;> simp only [wPre, wRest] at * <;> omega

/-- The witness is not trivial: the rest reads what the prefix wrote, and the prefix changes the
state. -/
theorem witness_nontrivial :
    (wRest 0).R 2 ∧ (wPre 0).W 2 ∧
    (wPre 0).run (fun l => if l = 1 then 7 else 0) 2 = 7 := by
  refine ⟨Or.inr rfl, rfl, ?_⟩; rfl

/-- `prefetch_correct_perm` instantiated on the witness loop. -/
theorem witness_prefetch_correct (n : Nat) {m : List (Op Nat Nat)}
    (hm : (upTo wPre n).Perm m) (s : State Nat Nat) :
    runAll (m ++ upTo wRest n) s = runAll (seqLoop wPre wRest n) s :=
  prefetch_correct_perm wPre wRest n (witness_indep n).1 (witness_indep n).2 hm s

end Psync

#print axioms Psync.interleaveAll_of_perm
#print axioms Psync.prefetch_correct_perm
#print axioms Psync.witness_prefetch_correct
