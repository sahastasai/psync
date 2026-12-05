import Loops

/-!
# A prefetched loop with streamed rests

`prefetch_correct` covers psync's prefetched loop as it runs today: every prefix, then every rest.
A loop whose rests are *streamed* runs item `i`'s rest as soon as the prefixes of items `0..=i`
have finished, while later prefixes are still running, so its CPU work overlaps its I/O.

`Streamed p r n b q l` says the list `l` is such a schedule so far:

- it has run the rests of items `0..b-1`, in item order;
- it has run the prefixes of items `0..b-1`, and of the items in `q`: the prefixes that have
  finished but whose rests have not run yet, in the order they finished.

A prefix may finish in any order (`pre`). A rest runs only once its own prefix has finished, and
only after the rests before it (`rest`). `streamed_correct` shows that every complete schedule ends
in the state of the loop as written, under the hypotheses of `prefetch_correct`.
-/

namespace Psync

variable {Loc Val : Type}

/-- A streamed schedule of a prefetched loop over `n` items, so far. -/
inductive Streamed (p r : Nat → Op Loc Val) (n : Nat) :
    Nat → List Nat → List (Op Loc Val) → Prop
  /-- Nothing has run. -/
  | nil : Streamed p r n 0 [] []
  /-- The prefix of item `j`, not finished yet and with no rest run, finishes. -/
  | pre {b : Nat} {q : List Nat} {l : List (Op Loc Val)} {j : Nat} :
      Streamed p r n b q l → b ≤ j → j < n → j ∉ q →
      Streamed p r n b (q ++ [j]) (l ++ [p j])
  /-- The next rest runs, its prefix having finished. -/
  | rest {b : Nat} {q : List Nat} {l : List (Op Loc Val)} :
      Streamed p r n b q l → b ∈ q →
      Streamed p r n (b + 1) (q.erase b) (l ++ [r b])

/-- $$(\forall j > b,\ y \mathrel{I} p_j) \wedge (\forall j \in q,\ b < j < n) \implies \forall x \in \mathrm{map}\ p\ q,\ x \mathrel{I} y$$

Every operation of `q.map p` is independent of `y`, when every index in `q` is above `b` and
`y` is independent of every later prefix. -/
theorem indep_map_above (p : Nat → Op Loc Val) (y : Op Loc Val) (b n : Nat) (q : List Nat)
    (hy : ∀ j, b < j → j < n → Independent y (p j)) (hq : ∀ j ∈ q, b < j ∧ j < n) :
    ∀ x ∈ q.map p, Independent x y := by
  intro x hx
  obtain ⟨j, hj, rfl⟩ := List.mem_map.mp hx
  exact (hy j (hq j hj).1 (hq j hj).2).symm

/-- $$\mathrm{Streamed}(b, q, l) \implies [\![ l ]\!](s) = [\![ \mathrm{seqLoop}(b) \mathbin{+\!\!+} \mathrm{map}\ p\ q ]\!](s)$$

**The invariant.** A streamed schedule so far ends where the first `b` items run as written,
followed by the finished prefixes still waiting for their rests. -/
theorem streamed_inv (p r : Nat → Op Loc Val) (n : Nat)
    (hp : ∀ i j, i < j → j < n → Independent (p i) (p j))
    (h : ∀ i j, i < j → j < n → Independent (r i) (p j))
    {b : Nat} {q : List Nat} {l : List (Op Loc Val)} (hs : Streamed p r n b q l) :
    (∀ j ∈ q, b ≤ j ∧ j < n) ∧ q.Nodup ∧
      ∀ s, runAll l s = runAll (seqLoop p r b ++ q.map p) s := by
  induction hs with
  | nil => exact ⟨(fun _ h => nomatch h), List.nodup_nil, (fun _ => rfl)⟩
  | @pre b q l j _ hbj hjn hjq ih =>
    obtain ⟨hq, hnd, hrun⟩ := ih
    refine ⟨?_, ?_, ?_⟩
    · intro k hk
      rcases List.mem_append.mp hk with hk | hk
      · exact hq k hk
      · rw [List.mem_singleton.mp hk]; exact ⟨hbj, hjn⟩
    · exact List.nodup_append.mpr
        ⟨hnd, (by simp), fun a ha c hc => by
          rw [List.mem_singleton.mp hc]; rintro rfl; exact hjq ha⟩
    · intro s
      rw [runAll_append, hrun, List.map_append, ← List.append_assoc, runAll_append (_ ++ _)]
      rfl
  | @rest b q l _ hbq ih =>
    obtain ⟨hq, hnd, hrun⟩ := ih
    obtain ⟨q1, q2, rfl⟩ := List.append_of_mem hbq
    have hnd' := hnd
    rw [List.nodup_append] at hnd'
    obtain ⟨_, hnd2, hdis⟩ := hnd'
    have hb1 : b ∉ q1 := fun hb => hdis b hb b List.mem_cons_self rfl
    have hb2 : b ∉ q2 := (List.nodup_cons.mp hnd2).1
    have herase : (q1 ++ b :: q2).erase b = q1 ++ q2 := by
      rw [List.erase_append_right _ hb1, List.erase_cons_head]
    -- Every other waiting prefix belongs to a later item.
    have habove : ∀ j ∈ q1 ++ q2, b < j ∧ j < n := by
      intro j hj
      have hj' : j ∈ q1 ++ b :: q2 := by
        rcases List.mem_append.mp hj with hj | hj
        · exact List.mem_append_left _ hj
        · exact List.mem_append_right _ (List.mem_cons_of_mem _ hj)
      obtain ⟨h1, h2⟩ := hq j hj'
      refine ⟨Nat.lt_of_le_of_ne h1 ?_, h2⟩
      rintro rfl
      rcases List.mem_append.mp hj with hj | hj
      · exact hb1 hj
      · exact hb2 hj
    have h1 : ∀ j ∈ q1, b < j ∧ j < n := fun j hj => habove j (List.mem_append_left _ hj)
    have h2 : ∀ j ∈ q2, b < j ∧ j < n := fun j hj => habove j (List.mem_append_right _ hj)
    have hpb := fun j hbj hjn => hp b j hbj hjn
    have hrb := fun j hbj hjn => h b j hbj hjn
    refine ⟨?_, ?_, ?_⟩
    · intro j hj
      rw [herase] at hj
      exact ⟨Nat.succ_le_of_lt (habove j hj).1, (habove j hj).2⟩
    · rw [herase]
      exact (List.nodup_append.mpr ⟨(List.nodup_append.mp hnd).1, (List.nodup_cons.mp hnd2).2,
        fun a ha c hc => hdis a ha c (List.mem_cons_of_mem _ hc)⟩)
    · intro s
      rw [herase, runAll_append, hrun]
      simp only [List.map_append, List.map_cons, runAll_append, seqLoop]
      show (r b).run (runAll (q2.map p) ((p b).run (runAll (q1.map p) (runAll (seqLoop p r b) s))))
        = runAll (q2.map p) (runAll (q1.map p)
            ((r b).run ((p b).run (runAll (seqLoop p r b) s))))
      rw [commute_list (r b) (q1.map p) (indep_map_above p (r b) b n q1 hrb h1),
        commute_list (p b) (q1.map p) (indep_map_above p (p b) b n q1 hpb h1),
        commute_list (r b) (q2.map p) (indep_map_above p (r b) b n q2 hrb h2)]

/-- $$\mathrm{PairwiseInd}(p) \wedge (\forall i < j < n,\ r_i \mathrel{I} p_j) \wedge \mathrm{Streamed}(n, q, l) \implies [\![ l ]\!](s) = [\![ \mathrm{seqLoop}(n) ]\!](s)$$

**L1, streamed.** A prefetched loop whose rests run as soon as their prefixes have finished, in
item order, while the prefixes finish in any order, ends in the state of the loop as written. The
hypotheses are those of `prefetch_correct`. -/
theorem streamed_correct (p r : Nat → Op Loc Val) (n : Nat)
    (hp : ∀ i j, i < j → j < n → Independent (p i) (p j))
    (h : ∀ i j, i < j → j < n → Independent (r i) (p j))
    {q : List Nat} {l : List (Op Loc Val)} (hs : Streamed p r n n q l) (s : State Loc Val) :
    runAll l s = runAll (seqLoop p r n) s := by
  obtain ⟨hq, _, hrun⟩ := streamed_inv p r n hp h hs
  have hnil : q = [] := by
    cases q with
    | nil => rfl
    | cons j _ => exact absurd (hq j List.mem_cons_self) (fun ⟨h1, h2⟩ => by omega)
  rw [hrun, hnil, List.map_nil, List.append_nil]

/-- $$\mathrm{Streamed}(n, [\,], p_0 \cdots p_{n-1}\, r_0 \cdots r_{n-1})$$

**Today's order is streamed too.** Every prefix first, in index order, then every rest: the
schedule `prefetch_seq` covers is one of these. -/
theorem prefixes_first_streamed (p r : Nat → Op Loc Val) (n : Nat) :
    Streamed p r n n [] (upTo p n ++ upTo r n) := by
  -- Every prefix first.
  have hpre : ∀ k, k ≤ n → Streamed p r n 0 (List.range k) (upTo p k) := by
    intro k
    induction k with
    | zero => intro _; exact Streamed.nil
    | succ k ih =>
      intro hk
      rw [List.range_succ]
      exact Streamed.pre (ih (Nat.le_of_succ_le hk)) (Nat.zero_le _) hk
        (fun hm => Nat.lt_irrefl _ (List.mem_range.mp hm))
  -- Then every rest, in order.
  have hrest : ∀ k, k ≤ n →
      Streamed p r n k ((List.range n).drop k) (upTo p n ++ upTo r k) := by
    intro k
    induction k with
    | zero => intro _; simpa [upTo] using hpre n (Nat.le_refl n)
    | succ k ih =>
      intro hk
      have hk' : k < n := hk
      have hmem : k ∈ (List.range n).drop k := by
        rw [List.drop_eq_getElem_cons (by simpa using hk')]
        simp
      have hdrop : ((List.range n).drop k).erase k = (List.range n).drop (k + 1) := by
        rw [List.drop_eq_getElem_cons (by simpa using hk')]
        simp
      have := Streamed.rest (ih (Nat.le_of_succ_le hk)) hmem
      rw [hdrop, List.append_assoc] at this
      exact this
  have := hrest n (Nat.le_refl n)
  rwa [show (List.range n).drop n = [] by simp] at this

/-- $$[\![ r_0, p_0 ]\!](0)(1) \ne [\![ \mathrm{seqLoop}(1) ]\!](0)(1)$$

**A rest must wait for its own prefix.** One item, whose prefix writes location 0 and whose rest
copies it to location 1. Both hypotheses of `streamed_correct` hold (one item has no pairs), so
only the `rest` rule's `b ∈ q` keeps `[r 0, p 0]` out of `Streamed`. That order ends differently. -/
theorem streamed_needs_own_prefix :
    let p : Nat → Op Nat Nat := fun _ => bump 0
    let r : Nat → Op Nat Nat := fun _ => copy 0 1
    runAll [r 0, p 0] (fun _ => 0) 1 ≠ runAll (seqLoop p r 1) (fun _ => 0) 1 := by
  intro p r
  simp [p, r, seqLoop, runAll, copy, bump]

end Psync

/-! ## Axiom audit -/

#print axioms Psync.streamed_correct
#print axioms Psync.prefixes_first_streamed
#print axioms Psync.streamed_needs_own_prefix
