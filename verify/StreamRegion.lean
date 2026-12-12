import LoopRegion

/-!
# Streamed executions of a certified loop

`LoopRegion.agree` covers the executions of a prefetched loop that psync generates without
`#[psync::stream]`: the carried level, then every prefix (interleaved), then every rest. A loop
under `#[psync::stream]` runs item `i`'s rest as soon as the prefixes of items `0..=i` have
finished, while later prefixes are still running.

`SExec p r n b d l` says the list of steps `l` is such an execution so far, step by step:

- `b` rests have run, in item order;
- `d j` steps of item `j`'s prefix have run, in order (`pre`), for any item from `b` on, in any
  interleaving;
- a rest runs as one block, which psync's streamed loops guarantee (their rests do not await),
  and only once its own prefix has finished (`rest`).

`LoopRegion.agree_streamed` proves that every complete streamed execution, after the carried
level, ends as the loop as written, from the same certificate and footprint premise as
`LoopRegion.agree`. `LoopRegion.toStreamStep` makes the streamed loop a step of the lane.
-/

namespace PsyncLoop
open PsyncWorld PsyncCert PsyncLane

variable {S A : Type}

/-- The steps of the prefixes of items `b, …, b+k-1` run so far: `d j` steps of item `j`'s. -/
def pend (p : Nat → List A) (d : Nat → Nat) : Nat → Nat → List A
  | _, 0 => []
  | b, k + 1 => (p b).take (d b) ++ pend p d (b + 1) k

/-- A streamed execution of a loop over `n` items, so far. -/
inductive SExec (p r : Nat → List A) (n : Nat) : Nat → (Nat → Nat) → List A → Prop
  /-- Nothing has run. -/
  | nil : SExec p r n 0 (fun _ => 0) []
  /-- The next step `x` of item `j`'s prefix runs; `j`'s rest has not run yet. -/
  | pre {b : Nat} {d : Nat → Nat} {l : List A} {j : Nat} {x : A} :
      SExec p r n b d l → b ≤ j → j < n → (p j).take (d j + 1) = (p j).take (d j) ++ [x] →
      SExec p r n b (fun k => if k = j then d j + 1 else d k) (l ++ [x])
  /-- The next rest runs, as one block, its prefix having finished. -/
  | rest {b : Nat} {d : Nat → Nat} {l : List A} :
      SExec p r n b d l → b < n → (p b).take (d b) = p b →
      SExec p r n (b + 1) d (l ++ r b)

/-- $$(\forall m \in [b, b+k),\ d_m = d'_m) \implies \mathrm{pend}_d(b, k) = \mathrm{pend}_{d'}(b, k)$$ -/
theorem pend_congr (p : Nat → List A) {d d' : Nat → Nat} :
    ∀ (b k : Nat), (∀ m, b ≤ m → m < b + k → d m = d' m) → pend p d b k = pend p d' b k
  | _, 0, _ => rfl
  | b, k + 1, h => by
    simp only [pend]
    rw [h b (Nat.le_refl b) (by omega),
      pend_congr p (b + 1) k (fun m h1 h2 => h m (by omega) (by omega))]

/-- $$b \le j < b + k \implies \mathrm{pend}(b, k) = \mathrm{pend}(b, j-b) \mathbin{+\!\!+} p_j{\restriction}d_j \mathbin{+\!\!+} \mathrm{pend}(j+1, b+k-j-1)$$ -/
theorem pend_split (p : Nat → List A) (d : Nat → Nat) (j : Nat) :
    ∀ (b k : Nat), b ≤ j → j < b + k →
      pend p d b k = pend p d b (j - b) ++ ((p j).take (d j) ++ pend p d (j + 1) (b + k - j - 1))
  | _, 0, _, h2 => by omega
  | b, k + 1, h1, h2 => by
    by_cases hb : b = j
    · subst hb
      simp only [pend, Nat.sub_self, List.nil_append]
      congr 2; omega
    · have := pend_split p d j (b + 1) k (by omega) (by omega)
      rw [show j - b = (j - (b + 1)) + 1 by omega]
      simp only [pend, List.append_assoc]
      rw [this, show b + 1 + k - j - 1 = b + (k + 1) - j - 1 by omega]

/-- $$y \in \mathrm{pend}(b, k) \implies \exists m \in [b, b+k),\ y \in p_m$$ -/
theorem mem_pend {p : Nat → List A} {d : Nat → Nat} {y : A} :
    ∀ {b k : Nat}, y ∈ pend p d b k → ∃ m, b ≤ m ∧ m < b + k ∧ y ∈ p m
  | _, 0, h => by cases h
  | b, k + 1, h => by
    rcases List.mem_append.mp h with h | h
    · exact ⟨b, Nat.le_refl b, by omega, List.mem_of_mem_take h⟩
    · obtain ⟨m, h1, h2, hm⟩ := mem_pend h
      exact ⟨m, by omega, by omega, hm⟩

theorem pend_zero (p : Nat → List A) : ∀ b k, pend p (fun _ => 0) b k = []
  | _, 0 => rfl
  | b, k + 1 => by simp [pend, pend_zero p (b + 1) k]

/-- $$\mathrm{SExec}(b, d, l) \implies [\![ l ]\!]_T(s) = [\![ \textstyle\prod_{i<b} p_i\, r_i \mathbin{+\!\!+} \mathrm{pend}_d(b, n-b) ]\!]_T(s)$$

**The invariant.** A streamed execution so far ends where the first `b` items run as written,
followed by the prefix steps run so far of the items after them, item by item. -/
theorem sexec_inv (T : Sys S A) (p r : Nat → List A) (n : Nat)
    (hpp : ∀ i j, i ≠ j → j < n → ∀ x ∈ p i, ∀ y ∈ p j, T.Ind x y)
    (hrp : ∀ i j, i < j → j < n → ∀ x ∈ r i, ∀ y ∈ p j, T.Ind x y)
    {b : Nat} {d : Nat → Nat} {l : List A} (h : SExec p r n b d l) :
    b ≤ n ∧ ∀ s, T.runAll l s = T.runAll (cat (fun i => p i ++ r i) b ++ pend p d b (n - b)) s := by
  induction h with
  | nil => exact ⟨Nat.zero_le n, fun s => by simp [pend_zero, cat, Sys.runAll]⟩
  | @pre b d l j x _ hbj hjn hx ih =>
    obtain ⟨hbn, hrun⟩ := ih
    refine ⟨hbn, fun s => ?_⟩
    have e1 := pend_split p d j b (n - b) hbj (by omega)
    have e2 := pend_split p (fun k => if k = j then d j + 1 else d k) j b (n - b) hbj (by omega)
    rw [pend_congr p b (j - b) (d' := d) (fun m _ h2 => by simp; omega),
      pend_congr p (j + 1) (b + (n - b) - j - 1) (d' := d) (fun m h1 _ => by simp; omega)] at e2
    simp only [if_true] at e2
    rw [e2, hx, T.runAll_append, hrun, e1]
    -- `x` moves ahead of the later items' prefix steps.
    have hP : ∀ y ∈ pend p d (j + 1) (b + (n - b) - j - 1), ∀ x' ∈ [x], T.Ind y x' := by
      intro y hy x' hx'
      obtain ⟨m, h1, h2, hm⟩ := mem_pend hy
      rw [List.mem_singleton.mp hx']
      have hxt : x ∈ (p j).take (d j + 1) := by rw [hx]; simp
      have hxj : x ∈ p j := List.mem_of_mem_take hxt
      exact hpp m j (by omega) hjn y hm x hxj
    simp only [List.append_assoc, T.runAll_append]
    exact swap T _ [x] hP _
  | @rest b d l _ hbn hfull ih =>
    obtain ⟨_, hrun⟩ := ih
    refine ⟨hbn, fun s => ?_⟩
    have e : pend p d b (n - b) = (p b).take (d b) ++ pend p d (b + 1) (n - (b + 1)) := by
      rw [show n - b = (n - (b + 1)) + 1 by omega]; rfl
    rw [T.runAll_append, hrun, e, hfull]
    -- The rest moves ahead of the later items' prefix steps.
    have hR : ∀ x ∈ r b, ∀ y ∈ pend p d (b + 1) (n - (b + 1)), T.Ind x y := by
      intro x hx y hy
      obtain ⟨m, h1, h2, hm⟩ := mem_pend hy
      exact hrp b m (by omega) (by omega) x hx y hm
    simp only [cat, List.append_assoc, T.runAll_append]
    exact (swap T (r b) _ hR _).symm

theorem cat_nil : ∀ n, cat (fun _ => ([] : List A)) n = []
  | 0 => rfl
  | n + 1 => by simp [cat, cat_nil n]

/-- $$\mathrm{SExec}(n, d, l) \implies [\![ l ]\!]_T(s) = [\![ p_{<n}\, r_{<n} ]\!]_T(s)$$

A complete streamed execution runs as every prefix, then every rest: the order of the loop
without `#[psync::stream]`. -/
theorem sexec_correct (T : Sys S A) (p r : Nat → List A) (n : Nat)
    (hpp : ∀ i j, i ≠ j → j < n → ∀ x ∈ p i, ∀ y ∈ p j, T.Ind x y)
    (hrp : ∀ i j, i < j → j < n → ∀ x ∈ r i, ∀ y ∈ p j, T.Ind x y)
    {d : Nat → Nat} {l : List A} (h : SExec p r n n d l) (s : S) :
    T.runAll l s = T.runAll (cat p n ++ cat r n) s := by
  rw [(sexec_inv T p r n hpp hrp h).2 s, Nat.sub_self]
  have := loop_seq T (fun _ => []) p r n (fun _ _ _ _ _ _ _ h => nomatch h)
    (fun _ _ _ _ _ _ _ h => nomatch h) hrp s
  simp only [cat_nil, List.nil_append] at this
  simp only [pend, List.append_nil]
  exact this.symm

variable {T : SysInv S A}

/-- The streamed executions of the loop in world `s`: the carried level, then a complete
streamed execution of the prefixes and rests. -/
def LoopRegion.StreamAllowed (L : LoopRegion T) (s : S) (ms : List (List A)) : Prop :=
  ∃ d l, ms = [cat L.c (L.count s), l] ∧ SExec L.p L.r (L.count s) (L.count s) d l

/-- $$\mathrm{StreamAllowed}(s, ms) \implies [\![ \mathrm{flatten}(ms) ]\!]_T(s) = \mathrm{spec}(s)$$

**The adapter for streamed rests**, with `LoopRegion.agree`'s shape and premises: for any
streamed execution chosen by the world, the loop agrees with the loop as written on every state
satisfying `Inv`. -/
theorem LoopRegion.agree_streamed (L : LoopRegion T) (exec : S → List (List A))
    (hx : ∀ s, L.StreamAllowed s (exec s)) (s : S) (hs : T.Inv s) :
    T.runAll (exec s).flatten s = L.spec s := by
  have hc := L.hc
  simp only [checkLoop, Bool.and_eq_true] at hc
  obtain ⟨⟨⟨⟨hpp, hrp⟩, hpc⟩, hrc⟩, _⟩ := hc
  have ind := fun i j (h : i ≠ j) => L.hind i j h
  obtain ⟨d, l, he, hse⟩ := hx s
  have hst := sexec_correct T.sub L.p L.r (L.count s)
    (fun i j hij _ => (ind i j hij).1 hpp)
    (fun i j hij _ => (ind i j (Nat.ne_of_lt hij)).2.1 hrp) hse
  have hseq := loop_seq T.sub L.c L.p L.r (L.count s)
    (fun i j hij _ => (ind i j (Nat.ne_of_lt hij)).2.2.1 hpc)
    (fun i j hij _ => (ind i j (Nat.ne_of_lt hij)).2.2.2 hrc)
    (fun i j hij _ => (ind i j (Nat.ne_of_lt hij)).2.1 hrp) ⟨s, hs⟩
  have h := congrArg Subtype.val (show T.sub.runAll (cat L.c (L.count s) ++ l) ⟨s, hs⟩ =
      T.sub.runAll (cat (fun i => L.c i ++ (L.p i ++ L.r i)) (L.count s)) ⟨s, hs⟩ by
    rw [T.sub.runAll_append, hst, ← T.sub.runAll_append, hseq])
  rw [T.sub_runAll, T.sub_runAll] at h
  rw [he]
  simpa [LoopRegion.spec] using h

/-- The streamed loop as a step of the lane. -/
def LoopRegion.toStreamStep (L : LoopRegion T) : Step T where
  spec := L.spec
  Allowed := L.StreamAllowed
  agree := L.agree_streamed

/-- $$p_0 = [x] \implies \mathrm{SExec}(1, 1, d, [x]\, r_0)$$

A witness for one item: its prefix's one step, then its rest, is a streamed execution. -/
theorem sexec_one (p r : Nat → List A) (x : A) (hp : p 0 = [x]) :
    SExec p r 1 1 (fun k => if k = 0 then 1 else 0) ([] ++ [x] ++ r 0) := by
  have h0 : SExec p r 1 0 (fun k => if k = 0 then (fun _ => 0) 0 + 1 else (fun _ => 0) k)
      ([] ++ [x]) := SExec.pre SExec.nil (Nat.le_refl 0) Nat.one_pos (by simp [hp])
  exact SExec.rest h0 Nat.one_pos (by simp [hp])

end PsyncLoop

/-! ## Axiom audit -/

#print axioms PsyncLoop.sexec_correct
#print axioms PsyncLoop.LoopRegion.agree_streamed
