import Lane

/-!
# A prefetched loop as a step of psync's lane (P3)

`Lane.lean` makes psync a member of the family whose steps are rewritten *regions*, each
certified by a `Cert` that `check` accepts (`Region.agree`). This file adds the other kind of step,
the **prefetched loop** (`book/src/guide/loops.md`), with the same shape (`LoopRegion.agree`), so
that one `PsyncLane.Program` holds both, and `gen_ok` is `Program.p5` for both.

The generated code for a loop over `n` items (`n` is fixed when the loop starts: `count s`):
1. **fission** (`c i`, possibly empty): the carried part of every item, in item order;
2. **prefetch**: every item's prefix `p i`, as one level of chains, `[p 0], …, [p (n-1)]`, which
   the bounded join runs in any interleaving (the bound only chooses the interleaving);
3. **rest**: every item's rest `r i`, in item order. When a prefix may exit, the rest step
   includes the replay of its recorded outcome (`Rethrow`), which is a guard in the world.

The loop as written runs `c 0, p 0, r 0, c 1, …`. When a prefix may exit, this is the *recording*
loop, in which every prefix runs and records its outcome. `Loops.lean`'s `prefetch_exits` bridges
it to sequential execution with exits, off the prefixes' own (dead) places, as `Exits.lean` does
for regions.

**The certificate.** `psync-cert` writes a `LoopCert`: one `Node` (places) for an item's prefix,
rest and carried part. In a place, the segment `item` stands for *the current item's own object*.
`checkLoop` decides, across two different items, that the blocks that move past each other are
independent. In doing so it treats two `item` segments as different objects: that is the premise
**P3a, distinct items** (`Loops.lean`, `prefetch_needs_distinct`), which is checked at run time for
targets the generated code compares (`target_check`) and is otherwise printed as a premise.

`LoopRegion.hind` is the footprint premise, as `Region.hind` is for a region: what the certificate
says is independent, really is, for two different items.
-/

namespace PsyncLoop
open PsyncWorld PsyncCert PsyncLane

/-! ## The certificate -/

/-- Overlap of two places of *different* items: `item` against `item` at the same position never
meets (P3a); `item` against anything else may, as a hole does. -/
def overlapAcross (holes : List Nat) (item : Nat) : Place → Place → Bool
  | [], _ => true
  | _, [] => true
  | a :: as, b :: bs =>
    if a == item && b == item then false
    else if a == b then overlapAcross holes item as bs
    else holes.contains a || holes.contains b || a == item || b == item

def anyOverlapAcross (holes : List Nat) (item : Nat) (xs ys : List Place) : Bool :=
  xs.any fun p => ys.any fun q => overlapAcross holes item p q

/-- Block `a` of one item and block `b` of a different item are independent. -/
def indAcross (holes : List Nat) (item : Nat) (a b : Node) : Bool :=
  !anyOverlapAcross holes item a.writes (b.reads ++ b.writes) &&
    !anyOverlapAcross holes item b.writes a.reads

/-- A prefetched loop's certificate. A loop without fission has an empty `carried` node. -/
structure LoopCert where
  /-- An item's prefix (`prefix` is a Lean keyword). -/
  pre : Node
  rest : Node
  carried : Node := {reads := [], writes := []}
  /-- The segment that stands for the current item's own object. -/
  item : Nat
  holes : List Nat := []
  /-- The prefix may exit (`?`, `return`, `break`, a panic). -/
  exits : Bool := false
  /-- `#[psync::speculate]`: running later items' prefixes past an exit is harmless. -/
  speculate : Bool := false
  /-- The prefix's own places: its outputs and its exit slot. They die with the loop. -/
  own : List Place := []
  /-- The carried part may exit (`take_then_write`: `return Err(..)` after `pending.remove`).
  The generated code runs every item's carried part first and replays that exit at its item's
  turn, so later items' carried parts have run past it. -/
  carriedExits : Bool := false
  /-- Places that die when the function exits early: owned locals such as `pending`. Later
  carried parts may write only these (and their own places) past an exit. -/
  dead : List Place := []
  /-- `#[psync::independent]`: the user says the items do not interfere (P9). It waives `pp` and
  `rp`, and the certificate then relies on the hint. -/
  independent : Bool := false
  deriving Repr

def LoopCert.pp (c : LoopCert) : Bool := c.independent || indAcross c.holes c.item c.pre c.pre
def LoopCert.rp (c : LoopCert) : Bool := c.independent || indAcross c.holes c.item c.rest c.pre
def LoopCert.pc (c : LoopCert) : Bool := indAcross c.holes c.item c.pre c.carried
def LoopCert.rc (c : LoopCert) : Bool := indAcross c.holes c.item c.rest c.carried

/-- `prefetch_exits`' `dead`: if the prefix may exit, it writes only its own places, unless the
loop is `speculate`. -/
def LoopCert.deadOK (c : LoopCert) : Bool :=
  (!c.exits || c.speculate || c.pre.writes.all fun w => c.own.any fun o => o.isPrefixOf w) &&
    (!c.carriedExits || c.speculate ||
      c.carried.writes.all fun w => (c.own ++ c.dead).any fun o => o.isPrefixOf w)

/-- The decidable checker for a loop certificate. -/
def checkLoop (c : LoopCert) : Bool := c.pp && c.rp && c.pc && c.rc && c.deadOK

/-! ## The reordering, over any system -/

variable {S A : Type}

/-- `f 0 ++ … ++ f (n-1)`. -/
def cat (f : Nat → List A) : Nat → List A
  | 0 => []
  | n + 1 => cat f n ++ f n

/-- The chains `[f 0], …, [f (n-1)]` of one level. -/
def chs (f : Nat → List A) : Nat → List (List A)
  | 0 => []
  | n + 1 => chs f n ++ [f n]

theorem mem_cat {f : Nat → List A} {n : Nat} {x : A} (h : x ∈ cat f n) :
    ∃ i, i < n ∧ x ∈ f i := by
  induction n with
  | zero => cases h
  | succ n ih =>
    rcases List.mem_append.mp h with h | h
    · obtain ⟨i, hi, hx⟩ := ih h
      exact ⟨i, Nat.lt_succ_of_lt hi, hx⟩
    · exact ⟨n, Nat.lt_succ_self n, h⟩

theorem mem_chs {f : Nat → List A} {n : Nat} {c : List A} (h : c ∈ chs f n) :
    ∃ i, i < n ∧ c = f i := by
  induction n with
  | zero => cases h
  | succ n ih =>
    rcases List.mem_append.mp h with h | h
    · obtain ⟨i, hi, rfl⟩ := ih h
      exact ⟨i, Nat.lt_succ_of_lt hi, rfl⟩
    · exact ⟨n, Nat.lt_succ_self n, List.mem_singleton.mp h⟩

theorem flatten_chs (f : Nat → List A) (n : Nat) : (chs f n).flatten = cat f n := by
  induction n with
  | zero => rfl
  | succ n ih => simp only [chs, cat, List.flatten_append, ih, List.flatten_cons,
      List.flatten_nil, List.append_nil]

/-- Two blocks whose steps are pairwise independent swap. -/
theorem swap (T : Sys S A) (xs ys : List A) (h : ∀ x ∈ xs, ∀ y ∈ ys, T.Ind x y) (s : S) :
    T.runAll ys (T.runAll xs s) = T.runAll xs (T.runAll ys s) := by
  induction ys generalizing s with
  | nil => rfl
  | cons y ys ih =>
    show T.runAll ys (T.run y (T.runAll xs s)) = T.runAll xs (T.runAll ys (T.run y s))
    rw [← T.commute_list y xs (fun x hx => h x hx y List.mem_cons_self),
      ih (fun x hx y' hy => h x hx y' (List.mem_cons_of_mem _ hy))]

/-- $$[\![ c_{<n}\ p_{<n}\ r_{<n} ]\!]_T(s) = [\![ \textstyle\prod_{i<n} c_i\, p_i\, r_i ]\!]_T(s)$$

**Fission and prefetch, in order.** Carried parts first, then prefixes, then rests, is the loop as
written, if each block that moves ahead of an earlier item's block is independent of it. -/
theorem loop_seq (T : Sys S A) (c p r : Nat → List A) (n : Nat)
    (hpc : ∀ i j, i < j → j < n → ∀ x ∈ p i, ∀ y ∈ c j, T.Ind x y)
    (hrc : ∀ i j, i < j → j < n → ∀ x ∈ r i, ∀ y ∈ c j, T.Ind x y)
    (hrp : ∀ i j, i < j → j < n → ∀ x ∈ r i, ∀ y ∈ p j, T.Ind x y) (s : S) :
    T.runAll (cat c n ++ (cat p n ++ cat r n)) s =
      T.runAll (cat (fun i => c i ++ (p i ++ r i)) n) s := by
  induction n generalizing s with
  | zero => rfl
  | succ n ih =>
    have lt := Nat.lt_succ_self n
    have hP : ∀ x ∈ cat p n, ∀ y ∈ c n, T.Ind x y := fun x hx y hy => by
      obtain ⟨i, hi, hx⟩ := mem_cat hx; exact hpc i n hi lt x hx y hy
    have hR : ∀ x ∈ cat r n, ∀ y ∈ c n ++ p n, T.Ind x y := fun x hx y hy => by
      obtain ⟨i, hi, hx⟩ := mem_cat hx
      rcases List.mem_append.mp hy with hy | hy
      · exact hrc i n hi lt x hx y hy
      · exact hrp i n hi lt x hx y hy
    have ih' := ih (fun i j hij hj => hpc i j hij (Nat.lt_succ_of_lt hj))
      (fun i j hij hj => hrc i j hij (Nat.lt_succ_of_lt hj))
      (fun i j hij hj => hrp i j hij (Nat.lt_succ_of_lt hj)) s
    simp only [cat, T.runAll_append] at ih' ⊢
    -- c n past the earlier prefixes, then c n ++ p n past the earlier rests
    rw [← swap T (cat p n) (c n) hP, ← T.runAll_append (c n) (p n),
      ← swap T (cat r n) (c n ++ p n) hR, ih', T.runAll_append]

/-! ## The loop as a step of the lane -/

/-- A prefetched loop: its certificate, what each item's blocks mean, how many items a run has,
and the footprint premise. -/
structure LoopRegion (T : SysInv S A) where
  cert : LoopCert
  count : S → Nat
  c : Nat → List A
  p : Nat → List A
  r : Nat → List A
  /-- The footprint premise: for two different items, what the certificate says is independent
  really is (with `item` segments distinct: P3a). -/
  hind : ∀ i j, i ≠ j →
    (cert.pp = true → ∀ x ∈ p i, ∀ y ∈ p j, T.Ind x y) ∧
    (cert.rp = true → ∀ x ∈ r i, ∀ y ∈ p j, T.Ind x y) ∧
    (cert.pc = true → ∀ x ∈ p i, ∀ y ∈ c j, T.Ind x y) ∧
    (cert.rc = true → ∀ x ∈ r i, ∀ y ∈ c j, T.Ind x y)
  hc : checkLoop cert = true

variable {T : SysInv S A}

/-- The loop as written (recording form), over the items of this run. -/
def LoopRegion.spec (L : LoopRegion T) (s : S) : S :=
  T.runAll (cat (fun i => L.c i ++ (L.p i ++ L.r i)) (L.count s)) s

/-- The generated schedule for `n` items: carried parts, the prefix level, the rests. -/
def LoopRegion.levels (L : LoopRegion T) (n : Nat) : List (List (List A)) :=
  [[cat L.c n], chs L.p n, [cat L.r n]]

/-- The executions the generated code allows, in world `s`. -/
def LoopRegion.Allowed (L : LoopRegion T) (s : S) (ms : List (List A)) : Prop :=
  Execs (L.levels (L.count s)) ms

/-- One chain is a pairwise-independent level. -/
theorem pairwise_one (T : Sys S A) (c : List A) : T.PairwiseInd [c] :=
  ⟨fun _ h => (nomatch h), trivial⟩

theorem pairwise_snoc (T : Sys S A) {cs : List (List A)} {c : List A}
    (hp : T.PairwiseInd cs) (hc : ∀ c' ∈ cs, ∀ x ∈ c', ∀ y ∈ c, T.Ind x y) :
    T.PairwiseInd (cs ++ [c]) := by
  induction cs with
  | nil => exact pairwise_one T c
  | cons d cs ih =>
    refine ⟨?_, ih hp.2 (fun c' hc' => hc c' (List.mem_cons_of_mem _ hc'))⟩
    intro c' hc' x hx y hy
    rcases List.mem_append.mp hc' with hc' | hc'
    · exact hp.1 c' hc' x hx y hy
    · rw [List.mem_singleton.mp hc'] at hy
      exact hc d List.mem_cons_self x hx y hy

/-- $$\mathrm{Execs}(\mathit{levels}(n), ms) \implies [\![ \mathrm{flatten}(ms) ]\!]_T(s) = \mathrm{spec}(s)$$

**The adapter**, with `Region.agree`'s shape: for any allowed execution chosen by the world, the
loop as scheduled agrees with the loop as written on every state satisfying `Inv`. -/
theorem LoopRegion.agree (L : LoopRegion T) (exec : S → List (List A))
    (hx : ∀ s, L.Allowed s (exec s)) (s : S) (hs : T.Inv s) :
    T.runAll (exec s).flatten s = L.spec s := by
  have hc := L.hc
  simp only [checkLoop, Bool.and_eq_true] at hc
  obtain ⟨⟨⟨⟨hpp, hrp⟩, hpc⟩, hrc⟩, _⟩ := hc
  have ind := fun i j (h : i ≠ j) => L.hind i j h
  have hlev : ∀ cs ∈ L.levels (L.count s), T.sub.PairwiseInd cs := by
    intro cs hcs
    simp only [LoopRegion.levels, List.mem_cons, List.mem_nil_iff, or_false] at hcs
    rcases hcs with rfl | rfl | rfl
    · exact pairwise_one _ _
    · clear hx
      have : ∀ k, k ≤ L.count s → T.sub.PairwiseInd (chs L.p k) := by
        intro k hk
        induction k with
        | zero => trivial
        | succ k ih =>
          refine pairwise_snoc _ (ih (Nat.le_of_succ_le hk)) ?_
          intro c' hc' x hx y hy
          obtain ⟨i, hi, rfl⟩ := mem_chs hc'
          exact (ind i k (Nat.ne_of_lt hi)).1 hpp x hx y hy
      exact this (L.count s) (Nat.le_refl _)
    · exact pairwise_one _ _
  have hruns := execs_runs T.sub hlev (hx s)
  have h := T.sub.levels_correct hruns ⟨s, hs⟩
  have h' := congrArg Subtype.val h
  rw [T.sub_runAll, T.sub_runAll] at h'
  rw [h']
  simp only [LoopRegion.levels, List.map_cons, List.map_nil, List.flatten_cons,
    List.flatten_nil, List.append_nil, flatten_chs]
  have hseq := congrArg Subtype.val (loop_seq T.sub L.c L.p L.r (L.count s)
    (fun i j hij _ => (ind i j (Nat.ne_of_lt hij)).2.2.1 hpc)
    (fun i j hij _ => (ind i j (Nat.ne_of_lt hij)).2.2.2 hrc)
    (fun i j hij _ => (ind i j (Nat.ne_of_lt hij)).2.1 hrp) ⟨s, hs⟩)
  rw [T.sub_runAll, T.sub_runAll] at hseq
  exact hseq

/-! ## Regions and loops as the steps of one program

A `Step` is what the lane needs of a program step: a spec, the executions allowed, and the
adapter. Regions and loops both give one, so `Program` can hold either (proposal for
`Lane.lean`; `Program.region : Nat → Region T` becomes `Nat → Step T`). -/

structure Step (T : SysInv S A) where
  spec : S → S
  Allowed : S → List (List A) → Prop
  agree : ∀ exec : S → List (List A), (∀ s, Allowed s (exec s)) →
    ∀ s, T.Inv s → T.runAll (exec s).flatten s = spec s

def _root_.PsyncLane.Region.toStep (r : Region T) : Step T where
  spec := r.spec
  Allowed := fun _ ms => r.Allowed ms
  agree := fun exec hx s hs => r.agree exec hx s hs

def LoopRegion.toStep (L : LoopRegion T) : Step T where
  spec := L.spec
  Allowed := L.Allowed
  agree := L.agree


/-! ## Example: `fan_out` (tests/graph.rs), written by hand as psync-cert's target

```rust
for item in items {
    let doubled = io(T, if item == 99 { Err(..) } else { Ok(item * 2) }).await?;   // prefix
    out.push(doubled);                                                              // rest
}
```

Segments: `0` = `n` (bindings), `1` = `item`, `2` = `doubled`, `3` = `out`, `4` = `x` (exit slots),
`5` = `w`, `6` = `io`, `9` = the current item's own object. A per-item place ends in `9`:
`n/item/$item`, `n/doubled/$item` (the prefix's output), and `x/$item` (its exit slot). -/

def fanOut : LoopCert where
  pre := { reads := [[0, 1, 9], [5, 6]], writes := [[0, 2, 9], [4, 9]] }
  rest := { reads := [[0, 2, 9], [4, 9], [0, 3]], writes := [[0, 3]] }
  item := 9
  exits := true
  own := [[0, 2, 9], [4, 9]]

/-- $$\mathrm{checkLoop}(\mathtt{fanOut}) = \mathsf{true}$$ -/
theorem fanOut_ok : checkLoop fanOut = true := by decide

/-- **Mutant: the prefix reads what the rest writes** (`out`, as `combine(total, item)` would):
`rp` fails, and the loop must stay in order. -/
def fanOutReadsOut : LoopCert :=
  { fanOut with pre := { fanOut.pre with reads := [[0, 1, 9], [5, 6], [0, 3]] } }

theorem fanOutReadsOut_rejected : checkLoop fanOutReadsOut = false := by decide

/-- **Mutant: the prefix may exit and writes the world** (`io` as a write, not `speculate`): `dead`
fails, and so does `pp` (every item writes `w/io`). -/
def fanOutWrites : LoopCert :=
  { fanOut with pre := { fanOut.pre with writes := [[0, 2, 9], [4, 9], [5, 6]] } }

theorem fanOutWrites_rejected : checkLoop fanOutWrites = false := by decide

/-- **Mutant: the target does not depend on the item.** The prefix writes one output for every
item (`n/doubled`, without `$item`): the items' prefixes collide. -/
def fanOutShared : LoopCert :=
  { fanOut with pre := { fanOut.pre with writes := [[0, 2], [4, 9]] }, own := [[0, 2], [4, 9]] }

theorem fanOutShared_rejected : checkLoop fanOutShared = false := by decide


/-- `take_then_write` (tests/graph.rs): fission whose carried part may exit.
`let Some(batch) = pending.remove(&table) else { continue }; if batch == 0 { return Err(..) }`
is carried; `written += io(T, batch).await` is the prefix (with `written +=` as the rest).
Segments: `7` = `pending`, `8` = `batch`, `10` = `written`, `11` = `table`. -/
def takeThenWrite : LoopCert where
  carried := { reads := [[0, 11, 9], [0, 7]], writes := [[0, 7], [0, 8, 9], [4, 9]] }
  pre := { reads := [[0, 8, 9], [5, 6]], writes := [[0, 2, 9]] }
  rest := { reads := [[0, 2, 9], [4, 9], [0, 10]], writes := [[0, 10]] }
  item := 9
  carriedExits := true
  own := [[0, 8, 9], [4, 9], [0, 2, 9]]
  dead := [[0, 7]]

theorem takeThenWrite_ok : checkLoop takeThenWrite = true := by decide

/-- Mutant: `pending` is borrowed from the caller (`&mut`), so it does not die on the exit, and a
later item's `remove` past the exit is visible. -/
def takeThenWriteBorrowed : LoopCert := { takeThenWrite with dead := [] }

theorem takeThenWriteBorrowed_rejected : checkLoop takeThenWriteBorrowed = false := by decide

/-- `deduplicated` (tests/graph.rs): `#[psync::independent]` over a read-modify-write cache. The
places say the items interfere (`cache`), and the hint waives it (P9). -/
def deduplicated : LoopCert where
  pre := { reads := [[0, 1, 9], [0, 12], [5, 6]], writes := [[0, 2, 9]] }
  rest := { reads := [[0, 2, 9], [0, 1, 9]], writes := [[0, 12]] }
  item := 9
  independent := true

theorem deduplicated_ok : checkLoop deduplicated = true := by decide

/-- Without the hint it is rejected: the rest writes `cache`, which a later prefix reads. -/
theorem deduplicated_needs_hint : checkLoop { deduplicated with independent := false } = false := by
  decide

/-- `fan_out` as a step of psync's lane, in any system whose independence covers its
certificate's (the footprint premise). -/
example (T : SysInv S A) (count : S → Nat) (p r : Nat → List A)
    (hind : ∀ i j, i ≠ j →
      (fanOut.pp = true → ∀ x ∈ p i, ∀ y ∈ p j, T.Ind x y) ∧
      (fanOut.rp = true → ∀ x ∈ r i, ∀ y ∈ p j, T.Ind x y) ∧
      (fanOut.pc = true → ∀ x ∈ p i, ∀ y ∈ ([] : List A), T.Ind x y) ∧
      (fanOut.rc = true → ∀ x ∈ r i, ∀ y ∈ ([] : List A), T.Ind x y)) : Step T :=
  LoopRegion.toStep ⟨fanOut, count, fun _ => [], p, r, hind, fanOut_ok⟩

end PsyncLoop

#print axioms PsyncLoop.LoopRegion.agree
