import StreamRegion

/-!
# Streamed rests on threads

A streamed loop (`StreamRegion.lean`) runs each rest as one block on the polling task. On threads,
the rests whose prefixes have all finished run together: their steps interleave. That needs one
more independence than a loop certificate checks: **the rests of two different items are
independent** (`rr`). A rest that pushes to a shared list fails it; one that writes its own item's
file passes.

`PExec` is `SExec` with a batch step: the rests of items `b, …, k-1`, whose prefixes have all
finished, run as any interleaving. `pexec_sexec` turns each such execution into a streamed one,
rests one by one, that ends in the same state, so `LoopRegion.agree_par` follows from the proof
for streamed rests.
-/

namespace PsyncLoop
open PsyncWorld PsyncCert PsyncLane

variable {S A : Type}

/-- Rests of two different items are independent. -/
def LoopCert.rr (c : LoopCert) : Bool := indAcross c.holes c.item c.rest c.rest

/-- The checker for a loop whose ready rests run on threads. -/
def checkParRests (c : LoopCert) : Bool := checkLoop c && c.rr

/-- The rests of items `b, …, b+j-1`, as the chains of one level. -/
def segR (r : Nat → List A) (b : Nat) : Nat → List (List A)
  | 0 => []
  | j + 1 => segR r b j ++ [r (b + j)]

/-- $$c \in \mathrm{segR}(b, j) \implies \exists i \in [b, b+j),\ c = r_i$$ -/
theorem mem_segR {r : Nat → List A} {b : Nat} {c : List A} :
    ∀ {j : Nat}, c ∈ segR r b j → ∃ i, b ≤ i ∧ i < b + j ∧ c = r i
  | 0, h => by cases h
  | j + 1, h => by
    rcases List.mem_append.mp h with h | h
    · obtain ⟨i, h1, h2, e⟩ := mem_segR h
      exact ⟨i, h1, by omega, e⟩
    · exact ⟨b + j, by omega, by omega, List.mem_singleton.mp h⟩

/-- A streamed execution in which a batch of ready rests may run interleaved. -/
inductive PExec (p r : Nat → List A) (n : Nat) : Nat → (Nat → Nat) → List A → Prop
  | nil : PExec p r n 0 (fun _ => 0) []
  | pre {b : Nat} {d : Nat → Nat} {l : List A} {j : Nat} {x : A} :
      PExec p r n b d l → b ≤ j → j < n → (p j).take (d j + 1) = (p j).take (d j) ++ [x] →
      PExec p r n b (fun k => if k = j then d j + 1 else d k) (l ++ [x])
  /-- The rests of items `b, …, b+j-1`, every one's prefix finished, run interleaved. -/
  | rests {b : Nat} {d : Nat → Nat} {l m : List A} {j : Nat} :
      PExec p r n b d l → b + j ≤ n → (∀ i, b ≤ i → i < b + j → (p i).take (d i) = p i) →
      InterleaveAll (segR r b j) m → PExec p r n (b + j) d (l ++ m)

/-- $$\mathrm{SExec}(b, d, l) \implies \mathrm{SExec}\bigl(b+j, d, l \mathbin{+\!\!+} r_b \cdots r_{b+j-1}\bigr)$$

Ready rests one after another are a streamed execution. -/
theorem sexec_rests (p r : Nat → List A) (n : Nat) {b : Nat} {d : Nat → Nat} {l : List A}
    (h : SExec p r n b d l) :
    ∀ j, b + j ≤ n → (∀ i, b ≤ i → i < b + j → (p i).take (d i) = p i) →
      SExec p r n (b + j) d (l ++ (segR r b j).flatten)
  | 0, _, _ => by simpa [segR] using h
  | j + 1, hn, hf => by
    have ih := sexec_rests p r n h j (by omega) (fun i h1 h2 => hf i h1 (by omega))
    have := SExec.rest ih (by omega) (hf (b + j) (by omega) (by omega))
    simpa [segR, List.flatten_append, List.append_assoc, Nat.add_assoc] using this

/-- $$\mathrm{PExec}(b, d, l) \implies \exists l',\ \mathrm{SExec}(b, d, l') \wedge \forall s,\ [\![ l ]\!]_T(s) = [\![ l' ]\!]_T(s)$$

**Batches of rests reduce to one rest at a time**, when the rests of different items are
independent. -/
theorem pexec_sexec (T : Sys S A) (p r : Nat → List A) (n : Nat)
    (hrr : ∀ i j, i ≠ j → ∀ x ∈ r i, ∀ y ∈ r j, T.Ind x y)
    {b : Nat} {d : Nat → Nat} {l : List A} (h : PExec p r n b d l) :
    ∃ l', SExec p r n b d l' ∧ ∀ s, T.runAll l s = T.runAll l' s := by
  induction h with
  | nil => exact ⟨[], SExec.nil, fun _ => rfl⟩
  | @pre b d l j x _ hbj hjn hx ih =>
    obtain ⟨l', hs, hrun⟩ := ih
    exact ⟨l' ++ [x], SExec.pre hs hbj hjn hx, fun s => by
      rw [T.runAll_append, T.runAll_append, hrun]⟩
  | @rests b d l m j _ hn hf hm ih =>
    obtain ⟨l', hs, hrun⟩ := ih
    refine ⟨l' ++ (segR r b j).flatten, sexec_rests p r n hs j hn hf, fun s => ?_⟩
    have hp : T.PairwiseInd (segR r b j) := by
      have : ∀ k, k ≤ j → T.PairwiseInd (segR r b k) := by
        intro k hk
        induction k with
        | zero => trivial
        | succ k ihk =>
          refine pairwise_snoc T (ihk (by omega)) ?_
          intro c' hc' x hx y hy
          obtain ⟨i, _, h2, rfl⟩ := mem_segR hc'
          exact hrr i (b + k) (by omega) x hx y hy
      exact this j (Nat.le_refl j)
    rw [T.runAll_append, T.runAll_append, hrun, T.level_correct hp hm]

variable {T : SysInv S A}

/-- A loop whose ready rests run on threads: a loop region, and the footprint premise for two
different items' rests. -/
structure ParLoopRegion (T : SysInv S A) extends LoopRegion T where
  hrr : ∀ i j, i ≠ j → cert.rr = true → ∀ x ∈ r i, ∀ y ∈ r j, T.Ind x y
  hpar : checkParRests cert = true

/-- The executions of the loop in world `s`: the carried level, then a complete streamed
execution whose ready rests may run interleaved. -/
def ParLoopRegion.Allowed (L : ParLoopRegion T) (s : S) (ms : List (List A)) : Prop :=
  ∃ d l, ms = [cat L.c (L.count s), l] ∧ PExec L.p L.r (L.count s) (L.count s) d l

/-- $$\mathrm{Allowed}_{\parallel}(s, ms) \implies [\![ \mathrm{flatten}(ms) ]\!]_T(s) = \mathrm{spec}(s)$$

**Rests on threads, correct:** with `checkParRests` and the footprint premise for rests, every
execution in which ready rests run interleaved, after the carried level, ends as the loop as
written. -/
theorem ParLoopRegion.agree_par (L : ParLoopRegion T) (exec : S → List (List A))
    (hx : ∀ s, L.Allowed s (exec s)) (s : S) (hs : T.Inv s) :
    T.runAll (exec s).flatten s = L.spec s := by
  have hpar := L.hpar
  simp only [checkParRests, Bool.and_eq_true] at hpar
  obtain ⟨hc, hrr⟩ := hpar
  simp only [checkLoop, Bool.and_eq_true] at hc
  obtain ⟨⟨⟨⟨hpp, hrp⟩, hpc⟩, hrc⟩, _⟩ := hc
  have ind := fun i j (h : i ≠ j) => L.hind i j h
  obtain ⟨d, l, he, hpe⟩ := hx s
  obtain ⟨l', hse, hrun⟩ := pexec_sexec T.sub L.p L.r (L.count s)
    (fun i j hij => L.hrr i j hij hrr) hpe
  have hst := sexec_correct T.sub L.p L.r (L.count s)
    (fun i j hij _ => (ind i j hij).1 hpp)
    (fun i j hij _ => (ind i j (Nat.ne_of_lt hij)).2.1 hrp) hse
  have hseq := loop_seq T.sub L.c L.p L.r (L.count s)
    (fun i j hij _ => (ind i j (Nat.ne_of_lt hij)).2.2.1 hpc)
    (fun i j hij _ => (ind i j (Nat.ne_of_lt hij)).2.2.2 hrc)
    (fun i j hij _ => (ind i j (Nat.ne_of_lt hij)).2.1 hrp) ⟨s, hs⟩
  have h := congrArg Subtype.val (show T.sub.runAll (cat L.c (L.count s) ++ l) ⟨s, hs⟩ =
      T.sub.runAll (cat (fun i => L.c i ++ (L.p i ++ L.r i)) (L.count s)) ⟨s, hs⟩ by
    rw [T.sub.runAll_append, hrun, hst, ← T.sub.runAll_append, hseq])
  rw [T.sub_runAll, T.sub_runAll] at h
  rw [he]
  simpa [LoopRegion.spec] using h

/-- The loop with rests on threads as a step of the lane. -/
def ParLoopRegion.toStep (L : ParLoopRegion T) : Step T where
  spec := L.spec
  Allowed := L.Allowed
  agree := L.agree_par


/-! ## The mutant -/

/-- Steps that write location `dst` with a function of the state; no two declared independent. -/
def setSys : Sys (Nat → Nat) ((Nat → Nat) → Nat → Nat) where
  run f s := f s
  Ind _ _ := False
  comm _ _ h := nomatch h

/-- $$\exists m,\ \mathrm{PExec}(2, 2, m) \wedge [\![ m ]\!](0)(1) \ne [\![ r_0\, r_1 ]\!](0)(1)$$

**Rests on threads need `rr`.** Two items with empty prefixes: item 0's rest sets location 0 to
1, and item 1's copies location 0 to location 1. Run as one batch, item 1's rest may go first, and
the loop ends differently from the loop as written. -/
theorem par_needs_rr :
    let r : Nat → List ((Nat → Nat) → Nat → Nat) := fun i =>
      if i = 0 then [fun s l => if l = 0 then 1 else s l]
      else [fun s l => if l = 1 then s 0 else s l]
    ∃ m, PExec (fun _ => []) r 2 2 (fun _ => 0) m ∧
      setSys.runAll m (fun _ => 0) 1 ≠ setSys.runAll (r 0 ++ r 1) (fun _ => 0) 1 := by
  intro r
  refine ⟨r 1 ++ r 0, ?_, ?_⟩
  · have hm : InterleaveAll (segR r 0 2) (r 1 ++ r 0) := by
      simp only [segR, List.nil_append, List.singleton_append]
      exact InterleaveAll.cons (InterleaveAll.cons InterleaveAll.nil
        (Interleave.left Interleave.nil)) (Interleave.right (Interleave.left Interleave.nil))
    have := PExec.rests (p := fun _ => []) (r := r) (n := 2) (b := 0) (j := 2) PExec.nil (by omega)
      (fun _ _ _ => rfl) hm
    simpa using this
  · simp [r, setSys, Sys.runAll]

end PsyncLoop

/-! ## Axiom audit -/

#print axioms PsyncLoop.pexec_sexec
#print axioms PsyncLoop.ParLoopRegion.agree_par
#print axioms PsyncLoop.par_needs_rr
