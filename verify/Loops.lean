import Exits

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
* `prefetch_exits`: prefixes that may `?`. Every prefix runs and records its outcome; the rest loop
  replays the outcomes in item order. The exit is the sequential loop's exit, and so is the state,
  except at the prefixes' own outputs (`dead`), provided a prefix writes nothing else.
  `prefetch_needs_dead` is the mutant.
* `fission_correct`: the carried parts first, in order, then the prefetched loop.
  `fission_needs_independence` is the mutant.

The family instance, with iterations as steps, is `LoopLane.lean` (`LaneInv`).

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


/-! ## Exits: a prefix that may `?`

The generated code runs every item's prefix with its outcome recorded, then, item by item,
rethrows the recorded outcome if it is an exit and otherwise runs the rest
(`if let Some(r) = __psync_e { Rethrow::rethrow(r)?; }`). The sequential loop stops at the first
exit. Prefixes of later items have run anyway. That is harmless if a prefix writes only its own
outputs, which die with the loop (`dead`): psync's rule that a prefix which writes anything else
stays in order when an earlier item may end the loop. `prefetch_needs_dead` shows the rule is needed.

The recorded outcome `e j` is the prefix's exit in the prefix level's program order. That any
interleaving records the same outcome is `level_correct` with `XOp.recording`, as in Exits.lean.
-/

variable {E : Type}

/-- A statement that never exits. -/
def noX (o : Op Loc Val) : XOp Loc Val E where
  op := o
  exit _ := none
  exit_dep _ _ _ := rfl

/-- Does nothing. -/
def idOp : Op Loc Val where
  run s := s
  R _ := False
  W _ := False
  frame _ _ _ := rfl
  local_dep _ _ _ _ h := h.elim

/-- The replay check: rethrow a recorded outcome. -/
def chk (o : Option E) : XOp Loc Val E where
  op := idOp
  exit _ := o
  exit_dep _ _ _ := rfl

/-- The loop as written, with exits: `p 0, r 0, …`, stopping at the first exit. -/
def seqLoopX (p : Nat → XOp Loc Val E) (r : Nat → Op Loc Val) : Nat → List (XOp Loc Val E)
  | 0 => []
  | k + 1 => seqLoopX p r k ++ [p k, noX (r k)]

/-- The rest loop of the generated code: check item `i`'s recorded outcome, then run its rest. -/
def restLoop (e : Nat → Option E) (r : Nat → Op Loc Val) : Nat → List (XOp Loc Val E)
  | 0 => []
  | k + 1 => restLoop e r k ++ [chk (e k), noX (r k)]

/-- `f k, f (k+1), …, f (k+m-1)`. -/
def ahead (f : Nat → Op Loc Val) (k : Nat) : Nat → List (Op Loc Val)
  | 0 => []
  | m + 1 => f k :: ahead f (k + 1) m

theorem ahead_snoc (f : Nat → Op Loc Val) (k m : Nat) :
    ahead f k (m + 1) = ahead f k m ++ [f (k + m)] := by
  induction m generalizing k with
  | zero => rfl
  | succ m ih =>
    show f k :: ahead f (k + 1) (m + 1) = f k :: ahead f (k + 1) m ++ [f (k + (m + 1))]
    rw [ih, Nat.add_right_comm, Nat.add_assoc]; rfl

theorem ahead_zero (f : Nat → Op Loc Val) (m : Nat) : ahead f 0 m = upTo f m := by
  induction m with
  | zero => rfl
  | succ m ih => rw [ahead_snoc, ih, Nat.zero_add]; rfl

theorem mem_ahead {f : Nat → Op Loc Val} {k m : Nat} {x : Op Loc Val} (h : x ∈ ahead f k m) :
    ∃ j, k ≤ j ∧ j < k + m ∧ x = f j := by
  induction m generalizing k with
  | zero => cases h
  | succ m ih =>
    rcases List.mem_cons.mp h with h | h
    · exact ⟨k, Nat.le_refl k, by omega, h⟩
    · obtain ⟨j, h1, h2, rfl⟩ := ih h
      exact ⟨j, by omega, by omega, rfl⟩

theorem seqX_append_none {xs ys : List (XOp Loc Val E)} {s t : State Loc Val}
    (h : seqX xs s = (t, none)) : seqX (xs ++ ys) s = seqX ys t := by
  induction xs generalizing s with
  | nil => cases h; rfl
  | cons x xs ih =>
    cases hx : x.exit s <;> simp only [seqX, hx, List.cons_append] at h ⊢ <;>
      first | exact ih h | exact h | cases h

theorem seqX_append_some {xs ys : List (XOp Loc Val E)} {s t : State Loc Val} {e : E}
    (h : seqX xs s = (t, some e)) : seqX (xs ++ ys) s = (t, some e) := by
  induction xs generalizing s with
  | nil => cases h
  | cons x xs ih =>
    cases hx : x.exit s <;> simp only [seqX, hx, List.cons_append] at h ⊢ <;>
      first | exact ih h | exact h | cases h

theorem seqX_none_run {xs : List (XOp Loc Val E)} {s t : State Loc Val}
    (h : seqX xs s = (t, none)) : t = runAll (xs.map XOp.op) s := by
  induction xs generalizing s with
  | nil => cases h; rfl
  | cons x xs ih =>
    cases hx : x.exit s <;> simp only [seqX, hx] at h <;> first | exact ih h | cases h

theorem seqLoopX_ops (p : Nat → XOp Loc Val E) (r : Nat → Op Loc Val) (k : Nat) :
    (seqLoopX p r k).map XOp.op = seqLoop (fun j => (p j).op) r k := by
  induction k with
  | zero => rfl
  | succ k ih => simp only [seqLoopX, seqLoop, List.map_append, ih]; rfl

section exits
variable (p : Nat → XOp Loc Val E) (r : Nat → Op Loc Val) (n : Nat) (dead : Loc → Prop)
  (e : Nat → Option E) (s : State Loc Val)

/-- The induction behind `prefetch_exits`: after `k` items, either both runs go on, the
prefetched one ahead by the prefixes of items `k … n-1`, or both have exited with the same
outcome, in states that agree off `dead`. -/
theorem prefetch_exits_aux
    (hind : ∀ i j, i < j → j < n → Independent (r i) (p j).op)
    (hdead : ∀ j, j < n → ∀ l, (p j).op.W l → dead l)
    (he : ∀ j, j < n → e j = (p j).exit (runAll (upTo (fun j => (p j).op) j) s))
    (k : Nat) (hk : k ≤ n) :
    (∀ σ, seqX (seqLoopX p r k) s = (σ, none) →
      seqX (restLoop e r k) (runAll (upTo (fun j => (p j).op) n) s) =
        (runAll (ahead (fun j => (p j).op) k (n - k)) σ, none)) ∧
    (∀ σ x, seqX (seqLoopX p r k) s = (σ, some x) →
      ∃ τ, seqX (restLoop e r k) (runAll (upTo (fun j => (p j).op) n) s) = (τ, some x) ∧
        ∀ l, ¬ dead l → τ l = σ l) := by
  induction k with
  | zero =>
    constructor
    · intro σ h
      change (s, none) = (σ, none) at h
      cases h
      show (runAll (upTo (fun j => (p j).op) n) s, none) = _
      rw [Nat.sub_zero, ahead_zero]
    · intro σ x h
      change (s, none) = (σ, some x) at h
      cases h
  | succ k ih =>
    obtain ⟨ih1, ih2⟩ := ih (Nat.le_of_succ_le hk)
    have hkn : k < n := hk
    have hsplit : ahead (fun j => (p j).op) k (n - k) =
        (p k).op :: ahead (fun j => (p j).op) (k + 1) (n - (k + 1)) := by
      rw [show n - k = (n - (k + 1)) + 1 by omega]; rfl
    have hA : ∀ y ∈ ahead (fun j => (p j).op) (k + 1) (n - (k + 1)), ∀ l, y.W l → dead l := by
      intro y hy l hw
      obtain ⟨j, h1, h2, rfl⟩ := mem_ahead hy
      exact hdead j (by omega) l hw
    rw [seqLoopX, restLoop]
    cases hseq : seqX (seqLoopX p r k) s with
    | mk σ o =>
    cases o with
    | some x =>
      obtain ⟨τ, hτ, hag⟩ := ih2 σ x hseq
      rw [seqX_append_some hseq, seqX_append_some hτ]
      constructor
      · intro σ' h; cases h
      · intro σ' x' h; cases h; exact ⟨τ, rfl, hag⟩
    | none =>
      have hτ := ih1 σ hseq
      rw [seqX_append_none hseq, seqX_append_none hτ, hsplit]
      -- the recorded outcome is the sequential one: no earlier rest writes what `p k` reads
      have hek : e k = (p k).exit σ := by
        rw [he k hkn]
        apply (p k).exit_dep
        intro l hr
        rw [seqX_none_run hseq, seqLoopX_ops,
          ← prefetch_seq (fun j => (p j).op) r k (fun i j hij hj => hind i j hij (by omega)) s,
          runAll_append]
        refine (runAll_frame _ l ?_ _).symm
        intro o ho hw
        obtain ⟨i, hi, rfl⟩ := mem_upTo ho
        exact ((hind i k hi hkn).1 l hw).1 hr
      cases hx : (p k).exit σ with
      | none =>
        have hs1 : seqX [p k, noX (r k)] σ = ((r k).run ((p k).op.run σ), none) := by
          simp [seqX, hx, noX]
        have hs2 : ∀ t, seqX [chk (e k), noX (r k)] t = ((r k).run t, none) := by
          intro t; simp [seqX, chk, hek, hx, noX, idOp]
        rw [hs1, hs2]
        constructor
        · intro σ' h
          cases h
          show ((r k).run (runAll (ahead (fun j => (p j).op) (k + 1) (n - (k + 1)))
            ((p k).op.run σ)), none) = _
          rw [commute_list (r k) _ ?_]
          intro y hy
          obtain ⟨j, h1, h2, rfl⟩ := mem_ahead hy
          exact (hind k j (by omega) (by omega)).symm
        · intro σ' x' h; cases h
      | some x =>
        have hs1 : seqX [p k, noX (r k)] σ = ((p k).op.run σ, some x) := by
          simp [seqX, hx]
        have hs2 : ∀ t, seqX [chk (e k), noX (r k)] t = (t, some x) := by
          intro t; simp [seqX, chk, hek, hx, idOp]
        rw [hs1, hs2]
        constructor
        · intro σ' h; cases h
        · intro σ' x' h
          cases h
          refine ⟨_, rfl, fun l hl => ?_⟩
          show runAll (ahead (fun j => (p j).op) (k + 1) (n - (k + 1))) ((p k).op.run σ) l = _
          exact runAll_frame _ l (fun y hy hw => hl (hA y hy l hw)) _

/-- $$[\![\mathrm{restLoop}(e)]\!]\bigl([\![p_0 \cdots p_{n-1}]\!](s)\bigr) \overset{\neg\mathrm{dead}}{=} \mathrm{seq}_X(\mathrm{seqLoopX}(n), s)$$

**L4, exits.** The prefetched loop, which runs every prefix and then replays the recorded outcomes
in item order, has the sequential loop's exit, and its state off the prefixes' dead outputs. With
no exit, the states are equal everywhere. -/
theorem prefetch_exits
    (hind : ∀ i j, i < j → j < n → Independent (r i) (p j).op)
    (hdead : ∀ j, j < n → ∀ l, (p j).op.W l → dead l)
    (he : ∀ j, j < n → e j = (p j).exit (runAll (upTo (fun j => (p j).op) j) s)) :
    (seqX (restLoop e r n) (runAll (upTo (fun j => (p j).op) n) s)).2 =
        (seqX (seqLoopX p r n) s).2 ∧
      ∀ l, ¬ dead l → (seqX (restLoop e r n) (runAll (upTo (fun j => (p j).op) n) s)).1 l =
        (seqX (seqLoopX p r n) s).1 l := by
  obtain ⟨h1, h2⟩ := prefetch_exits_aux p r n dead e s hind hdead he n (Nat.le_refl n)
  cases hseq : seqX (seqLoopX p r n) s with
  | mk σ o =>
  cases o with
  | none =>
    rw [h1 σ hseq, Nat.sub_self]
    exact ⟨rfl, fun _ _ => rfl⟩
  | some x =>
    obtain ⟨τ, hτ, hag⟩ := h2 σ x hseq
    rw [hτ]
    exact ⟨rfl, hag⟩

end exits

/-- Item 0's prefix always exits; item 1's prefix writes location 0, which is not dead. -/
def exitP : Nat → XOp Nat Nat Unit := fun i =>
  if i = 0 then { op := skip, exit := fun _ => some (), exit_dep := fun _ _ _ => rfl }
  else { op := copy 1 0, exit := fun _ => none, exit_dep := fun _ _ _ => rfl }

/-- $$[\![\mathrm{restLoop}]\!]([\![p_0 p_1]\!](0))(0) \ne \mathrm{seq}_X(\mathrm{seqLoopX}(2), 0).1(0)$$

**`dead` is needed.** A later prefix that writes live state changes the result of a loop that
exits at an earlier item. -/
theorem prefetch_needs_dead :
    (seqX (restLoop (fun j => (exitP j).exit (runAll (upTo (fun j => (exitP j).op) j)
        (fun l => if l = 1 then 7 else 0))) (fun _ => skip) 2)
      (runAll (upTo (fun j => (exitP j).op) 2) (fun l => if l = 1 then 7 else 0))).1 0 ≠
    (seqX (seqLoopX exitP (fun _ => skip) 2) (fun l => if l = 1 then 7 else 0)).1 0 := by
  simp [seqX, restLoop, seqLoopX, upTo, runAll, exitP, chk, noX, skip, copy, idOp]


/-! ## Fission: loop-carried state first

`for d in digests { if published.insert(d) { upload(d).await?; … } }`: the carried part `c i`
(here the `insert`, recording its result for item `i`) runs first for every item, in order. Then
the prefixes run, prefetched, and then the rests. The program is `c 0, p 0, r 0, c 1, …`; the run
is `c 0, …, c (n-1)`, the prefix level, then `r 0, …, r (n-1)`. A later carried part moves ahead
of earlier prefixes and rests, so it must be independent of them. -/

/-- The loop as written, with a carried part: `c 0, p 0, r 0, …`. -/
def seqLoop3 (c p r : Nat → Op Loc Val) : Nat → List (Op Loc Val)
  | 0 => []
  | n + 1 => seqLoop3 c p r n ++ [c n, p n, r n]

/-- $$(\forall i < j < n,\ p_i \mathrel{I} c_j \wedge r_i \mathrel{I} c_j \wedge r_i \mathrel{I} p_j) \implies [\![ c_{<n}\, p_{<n}\, r_{<n} ]\!](s) = [\![ \mathrm{seqLoop3}(n) ]\!](s)$$

**L5, fission, in order.** -/
theorem fission_seq (c p r : Nat → Op Loc Val) (n : Nat)
    (hpc : ∀ i j, i < j → j < n → Independent (p i) (c j))
    (hrc : ∀ i j, i < j → j < n → Independent (r i) (c j))
    (hrp : ∀ i j, i < j → j < n → Independent (r i) (p j)) (s : State Loc Val) :
    runAll (upTo c n ++ upTo p n ++ upTo r n) s = runAll (seqLoop3 c p r n) s := by
  induction n generalizing s with
  | zero => rfl
  | succ n ih =>
    have ih' := ih (fun i j hij hj => hpc i j hij (Nat.lt_succ_of_lt hj))
      (fun i j hij hj => hrc i j hij (Nat.lt_succ_of_lt hj))
      (fun i j hij hj => hrp i j hij (Nat.lt_succ_of_lt hj)) s
    have h1 : ∀ x ∈ upTo p n, Independent x (c n) := by
      intro x hx; obtain ⟨i, hi, rfl⟩ := mem_upTo hx; exact hpc i n hi (Nat.lt_succ_self n)
    have h2 : ∀ x ∈ upTo r n, Independent x (c n) := by
      intro x hx; obtain ⟨i, hi, rfl⟩ := mem_upTo hx; exact hrc i n hi (Nat.lt_succ_self n)
    have h3 : ∀ x ∈ upTo r n, Independent x (p n) := by
      intro x hx; obtain ⟨i, hi, rfl⟩ := mem_upTo hx; exact hrp i n hi (Nat.lt_succ_self n)
    simp only [upTo, seqLoop3, runAll_append] at ih' ⊢
    show (r n).run (runAll (upTo r n) ((p n).run (runAll (upTo p n)
        ((c n).run (runAll (upTo c n) s))))) =
      (r n).run ((p n).run ((c n).run (runAll (seqLoop3 c p r n) s)))
    rw [commute_list (c n) _ h1, commute_list (p n) _ h3, commute_list (c n) _ h2, ih']

/-- **L5, fission, as psync runs it:** the carried parts in order, the prefixes in any
interleaving of the level, then the rests in order. -/
theorem fission_correct (c p r : Nat → Op Loc Val) (n : Nat)
    (hpp : ∀ i j, i < j → j < n → Independent (p i) (p j))
    (hpc : ∀ i j, i < j → j < n → Independent (p i) (c j))
    (hrc : ∀ i j, i < j → j < n → Independent (r i) (c j))
    (hrp : ∀ i j, i < j → j < n → Independent (r i) (p j))
    {m : List (Op Loc Val)} (hm : InterleaveAll (chains p n) m) (s : State Loc Val) :
    runAll (upTo c n ++ m ++ upTo r n) s = runAll (seqLoop3 c p r n) s := by
  have hpw : PairwiseIndependent (chains p n) := by
    clear hm hpc hrc hrp
    induction n with
    | zero => trivial
    | succ n ih =>
      refine pairwise_snoc (ih (fun i j hij hj => hpp i j hij (Nat.lt_succ_of_lt hj))) ?_
      intro c' hc' x hx y hy
      obtain ⟨i, hi, rfl⟩ := mem_chains hc'
      rw [List.mem_singleton.mp hx, List.mem_singleton.mp hy]
      exact hpp i n hi (Nat.lt_succ_self n)
  rw [runAll_append, runAll_append, level_correct hpw hm, flatten_chains, ← runAll_append,
    ← runAll_append]
  rw [← List.append_assoc]
  exact fission_seq c p r n hpc hrc hrp s

/-- A carried part that a later item's carried part needs is fine (they stay in order), but one
that an *earlier* item's rest reads is not: item 1's carried part bumps the counter that item
0's rest copies out. -/
theorem fission_needs_independence :
    let c : Nat → Op Nat Nat := fun i => if i = 1 then bump 0 else skip
    let r : Nat → Op Nat Nat := fun i => if i = 0 then copy 0 2 else skip
    ¬ Independent (r 0) (c 1) ∧
      runAll (upTo c 2 ++ upTo (fun _ => skip) 2 ++ upTo r 2) (fun _ => 0) 2 ≠
        runAll (seqLoop3 c (fun _ => skip) r 2) (fun _ => 0) 2 := by
  intro c r
  refine ⟨fun hi => (hi.2 0 (show (0 : Nat) = 0 from rfl)) (show (0 : Nat) = 0 from rfl), ?_⟩
  simp [c, r, upTo, seqLoop3, runAll, copy, bump, skip]


/-! ## Distinct items: the prefixes must be pairwise independent

`prefetch_correct` needs `hpp`: no two prefixes conflict. psync's rule (`loops/shape.rs`, `refuses`)
refuses a prefix write whose target does not mention the item, and *assumes* that targets that
do mention it name different objects for different items (`book/src/safety/effects.md`, "Writes
across iterations"). For files, URLs and Redis keys whose targets can be evaluated ahead, the
generated code compares them first and runs the loop as written on a duplicate; otherwise the
premise is assumed. The mutant: a list with a duplicate key, whose two prefixes write the same
object, gives a different state when the join finishes them in the other order. -/

/-- `store[k] := v`. -/
def setTo (k v : Nat) : Op Nat Nat where
  run s := fun l => if l = k then v else s l
  R _ := False
  W l := l = k
  frame s l h := by simp only [if_neg h]
  local_dep _ _ _ l hl := by
    show (if l = k then v else _) = (if l = k then v else _)
    rw [if_pos hl, if_pos hl]

/-- $$[p_1, p_0] \in [p_0] \parallel [p_1] \wedge [\![ p_1 p_0\, r_0 r_1 ]\!](0)(5) \ne [\![ \mathrm{seqLoop}(2) ]\!](0)(5)$$

**Distinct items are needed.** Items 0 and 1 have the same key, 5. -/
theorem prefetch_needs_distinct :
    let p : Nat → Op Nat Nat := fun i => setTo 5 (i + 1)
    InterleaveAll (chains p 2) [p 1, p 0] ∧
      runAll ([p 1, p 0] ++ upTo (fun _ => skip) 2) (fun _ => 0) 5 ≠
        runAll (seqLoop p (fun _ => skip) 2) (fun _ => 0) 5 := by
  intro p
  refine ⟨?_, ?_⟩
  · show InterleaveAll ([] ++ [[p 0]] ++ [[p 1]]) [p 1, p 0]
    exact InterleaveAll.cons (InterleaveAll.cons InterleaveAll.nil (Interleave.left Interleave.nil))
      (Interleave.right (Interleave.left Interleave.nil))
  · simp [p, upTo, seqLoop, runAll, setTo, skip]

end Psync

#print axioms Psync.prefetch_correct
#print axioms Psync.prefetch_needs_independence
#print axioms Psync.prefetch_exits
#print axioms Psync.prefetch_needs_dead
#print axioms Psync.fission_correct
#print axioms Psync.fission_needs_independence
#print axioms Psync.prefetch_needs_distinct
