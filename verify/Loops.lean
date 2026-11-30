import Schedule

/-!
# Loops: prefetching a loop's prefix (P3)

What `#[psync::graph]` generates for a `for` loop (`book/src/guide/loops.md`): every item's
*prefix* (its leading awaited statements) runs first, at most `bound` at a time
(`join_all_bounded`), and then every item's *rest*, in item order. Item `i`'s prefix is the
operation `p i`, which writes its outputs to its own per-item locations, and its rest is `r i`.

* The program as written is `p 0, r 0, p 1, r 1, …` (`seqLoop`).
* The run is an interleaving of the chains `[p 0], …, [p (n-1)]`, followed by `r 0, …, r (n-1)`.

Proved here:
* `prefetch_two`: the smallest case, two items.
* `prefetch_seq`: for every `n`, running all the prefixes in order and then all the rests gives
  the loop's state, if no rest is in conflict with a *later* prefix (`Independent (r i) (p j)`,
  `i < j`).
* `prefetch_correct`: the same for every interleaving of the prefixes, if the prefixes are
  pairwise independent. The bound only chooses an interleaving, so it does not appear.
* `prefetch_needs_independence`: the mutant. A rest that writes the running total, which the next
  prefix reads, gives a different state, so the hypothesis is needed.

    lake build PsyncVerify
-/

namespace Psync

variable {Loc Val : Type}

/-- The loop as written: `p 0, r 0, …, p (n-1), r (n-1)`. -/
def seqLoop (p r : Nat → Op Loc Val) : Nat → List (Op Loc Val)
  | 0 => []
  | n + 1 => seqLoop p r n ++ [p n, r n]

/-- `p 0, …, p (n-1)`. -/
def upTo (f : Nat → Op Loc Val) : Nat → List (Op Loc Val)
  | 0 => []
  | n + 1 => upTo f n ++ [f n]

/-- The prefix chains, one per item: `[p 0], …, [p (n-1)]`. -/
def chains (p : Nat → Op Loc Val) : Nat → List (List (Op Loc Val))
  | 0 => []
  | n + 1 => chains p n ++ [[p n]]

theorem mem_upTo {f : Nat → Op Loc Val} {n : Nat} {x : Op Loc Val} (h : x ∈ upTo f n) :
    ∃ i, i < n ∧ x = f i := by
  induction n with
  | zero => cases h
  | succ n ih =>
    rcases List.mem_append.mp h with h | h
    · obtain ⟨i, hi, rfl⟩ := ih h
      exact ⟨i, Nat.lt_succ_of_lt hi, rfl⟩
    · exact ⟨n, Nat.lt_succ_self n, List.mem_singleton.mp h⟩

theorem mem_chains {p : Nat → Op Loc Val} {n : Nat} {c : List (Op Loc Val)}
    (h : c ∈ chains p n) : ∃ i, i < n ∧ c = [p i] := by
  induction n with
  | zero => cases h
  | succ n ih =>
    rcases List.mem_append.mp h with h | h
    · obtain ⟨i, hi, rfl⟩ := ih h
      exact ⟨i, Nat.lt_succ_of_lt hi, rfl⟩
    · exact ⟨n, Nat.lt_succ_self n, List.mem_singleton.mp h⟩

theorem flatten_chains (p : Nat → Op Loc Val) (n : Nat) :
    (chains p n).flatten = upTo p n := by
  induction n with
  | zero => rfl
  | succ n ih => simp only [chains, upTo, List.flatten_append, ih, List.flatten_cons,
      List.flatten_nil, List.append_nil]

/-- Appending a chain independent of every earlier one keeps a level pairwise independent. -/
theorem pairwise_snoc {cs : List (List (Op Loc Val))} {c : List (Op Loc Val)}
    (hp : PairwiseIndependent cs) (hc : ∀ c' ∈ cs, ∀ x ∈ c', ∀ y ∈ c, Independent x y) :
    PairwiseIndependent (cs ++ [c]) := by
  induction cs with
  | nil => exact ⟨fun c' hc' => (nomatch hc'), trivial⟩
  | cons d cs ih =>
    refine ⟨?_, ih hp.2 (fun c' hc' => hc c' (List.mem_cons_of_mem _ hc'))⟩
    intro c' hc' x hx y hy
    rcases List.mem_append.mp hc' with hc' | hc'
    · exact hp.1 c' hc' x hx y hy
    · rw [List.mem_singleton.mp hc'] at hy
      exact hc d List.mem_cons_self x hx y hy

/-- $$\mathrm{Independent}(r_0, p_1) \implies [\![ p_0, p_1, r_0, r_1 ]\!](s) = [\![ p_0, r_0, p_1, r_1 ]\!](s)$$

**The smallest case.** Two items: the second prefix moves ahead of the first rest. -/
theorem prefetch_two (p0 r0 p1 r1 : Op Loc Val) (h : Independent r0 p1) (s : State Loc Val) :
    runAll [p0, p1, r0, r1] s = runAll [p0, r0, p1, r1] s := by
  show r1.run (r0.run (p1.run (p0.run s))) = r1.run (p1.run (r0.run (p0.run s)))
  rw [commute r0 p1 h]

/-- $$(\forall i < j < n,\ r_i \mathrel{I} p_j) \implies [\![ p_0 \cdots p_{n-1}\, r_0 \cdots r_{n-1} ]\!](s) = [\![ \mathrm{seqLoop}(n) ]\!](s)$$

**L1, every `n`.** All the prefixes first, then all the rests, gives the loop's state, if no rest
is in conflict with a later prefix. -/
theorem prefetch_seq (p r : Nat → Op Loc Val) (n : Nat)
    (h : ∀ i j, i < j → j < n → Independent (r i) (p j)) (s : State Loc Val) :
    runAll (upTo p n ++ upTo r n) s = runAll (seqLoop p r n) s := by
  induction n generalizing s with
  | zero => rfl
  | succ n ih =>
    have hr : ∀ x ∈ upTo r n, Independent x (p n) := by
      intro x hx
      obtain ⟨i, hi, rfl⟩ := mem_upTo hx
      exact h i n hi (Nat.lt_succ_self n)
    have ih' := ih (fun i j hij hj => h i j hij (Nat.lt_succ_of_lt hj)) s
    simp only [upTo, seqLoop, runAll_append] at ih' ⊢
    show (r n).run (runAll (upTo r n) ((p n).run (runAll (upTo p n) s))) =
      (r n).run ((p n).run (runAll (seqLoop p r n) s))
    rw [commute_list (p n) (upTo r n) hr, ih']

/-- $$\mathrm{PairwiseInd}(p) \wedge (\forall i < j < n,\ r_i \mathrel{I} p_j) \wedge m \in \textstyle\Vert_{i<n} [p_i] \implies [\![ m \mathbin{+\!\!+} r_0 \cdots r_{n-1} ]\!](s) = [\![ \mathrm{seqLoop}(n) ]\!](s)$$

**L1.** psync's prefetched loop: the prefixes in any interleaving the bounded join allows, then
the rests in order, end in the state of the loop as written. -/
theorem prefetch_correct (p r : Nat → Op Loc Val) (n : Nat)
    (hp : ∀ i j, i < j → j < n → Independent (p i) (p j))
    (h : ∀ i j, i < j → j < n → Independent (r i) (p j))
    {m : List (Op Loc Val)} (hm : InterleaveAll (chains p n) m) (s : State Loc Val) :
    runAll (m ++ upTo r n) s = runAll (seqLoop p r n) s := by
  have hpw : PairwiseIndependent (chains p n) := by
    clear hm h
    induction n with
    | zero => trivial
    | succ n ih =>
      refine pairwise_snoc (ih (fun i j hij hj => hp i j hij (Nat.lt_succ_of_lt hj))) ?_
      intro c' hc' x hx y hy
      obtain ⟨i, hi, rfl⟩ := mem_chains hc'
      rw [List.mem_singleton.mp hx, List.mem_singleton.mp hy]
      exact hp i n hi (Nat.lt_succ_self n)
  rw [runAll_append, level_correct hpw hm, flatten_chains, ← runAll_append]
  exact prefetch_seq p r n h s

/-! ## The mutant: a rest that writes what the next prefix reads

Location 0 is the running total. Item 0's rest adds one to it; item 1's prefix copies it to
location 2, its output. Sequentially the copy sees 1; prefetched, it sees 0. -/

/-- Does nothing. -/
def skip : Op Nat Nat where
  run s := s
  R _ := False
  W _ := False
  frame _ _ _ := rfl
  local_dep _ _ _ _ h := h.elim

/-- `total += 1`, at location `k`. -/
def bump (k : Nat) : Op Nat Nat where
  run s := fun l => if l = k then s k + 1 else s l
  R l := l = k
  W l := l = k
  frame s l h := by simp only [if_neg h]
  local_dep s s' h l hl := by
    show (if l = k then s k + 1 else s l) = (if l = k then s' k + 1 else s' l)
    rw [if_pos hl, if_pos hl, h k rfl]

/-- `dst := src`: a prefix that reads `src` and writes its output `dst`. -/
def copy (src dst : Nat) : Op Nat Nat where
  run s := fun l => if l = dst then s src else s l
  R l := l = src
  W l := l = dst
  frame s l h := by simp only [if_neg h]
  local_dep s s' h l hl := by
    show (if l = dst then s src else s l) = (if l = dst then s' src else s' l)
    rw [if_pos hl, if_pos hl, h src rfl]

/-- $$\neg\,\mathrm{Independent}(r_0, p_1) \wedge [\![ p_0, p_1, r_0, r_1 ]\!](0)(2) \ne [\![ \mathrm{seqLoop}(2) ]\!](0)(2)$$

**The hypothesis is needed.** -/
theorem prefetch_needs_independence :
    let p : Nat → Op Nat Nat := fun i => if i = 1 then copy 0 2 else skip
    let r : Nat → Op Nat Nat := fun i => if i = 0 then bump 0 else skip
    ¬ Independent (r 0) (p 1) ∧
      runAll (upTo p 2 ++ upTo r 2) (fun _ => 0) 2 ≠ runAll (seqLoop p r 2) (fun _ => 0) 2 := by
  intro p r
  refine ⟨?_, ?_⟩
  · intro hi
    exact (hi.1 0 (show (0 : Nat) = 0 from rfl)).1 (show (0 : Nat) = 0 from rfl)
  · simp [p, r, upTo, seqLoop, runAll, copy, bump, skip]

end Psync

#print axioms Psync.prefetch_correct
#print axioms Psync.prefetch_needs_independence
