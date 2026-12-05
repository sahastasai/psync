import Footprint
import LoopRegion

/-!
# A loop's footprint premise, decided against real statements

`LoopRegion.hind` is the premise of a prefetched loop: for two *different* items, the blocks the
certificate lets move past each other are independent. For a region, `Footprint.lean` decides the
same kind of premise against compiled statements (`hindB`). A loop needs one more idea, because
its items are unboundedly many: the body is compiled once, and each item runs a copy of it.

**The item.** In the compiled body, the item is a local `H`. Item `i`'s copy of a statement is the
statement with `H` read as element `i` of the collection `A` (`itemσ H A i`: the place `_H.f`
becomes `_A[i].f`). Every other local is left as it is. Two different items' copies then touch
`_A[i]` and `_A[j]`, which do not overlap. That is premise P3a, distinct items, made literal: the
items are different elements.

**The check.** `overlapH` compares two places of the *template* body as two different items'
copies would: two places under the item never overlap; a place under the item overlaps any place
of the collection itself; other places overlap as usual. `disjointH` and `loopHindB` lift it as
`disjointB` and `hindB` do, and `hind_of_loopHindB` proves that a `true` answer gives the premise
for every pair of different items, in the system `memSys` whose independence is disjoint
footprints. `LoopRegion.ofStmts` then builds the loop as a step of psync's lane with no premise left
open but the certificate's own check.
-/

namespace PsyncFootprint
open PsyncLoop PsyncLane PsyncWorld

/-- Item `i`'s reading of local `k`: the item `H` is element `i` of the collection `A`; every
other local is itself. -/
def itemσ (H A i : Nat) (k : Nat) : Pl := if k = H then (A, [i]) else (k, [])

/-- Item `i`'s copy of a statement. -/
def Stmt.inst (H A i : Nat) (s : Stmt) : Stmt := s.subst (itemσ H A i)

/-- Two places of the template body may overlap in two different items' copies. -/
def overlapH (H A : Nat) (p q : Pl) : Bool :=
  if p.1 = H then (if q.1 = H then false else q.1 == A)
  else if q.1 = H then p.1 == A
  else overlapPl p q

/-- $$\mathrm{lpre}(i :: a,\ j :: b) = \mathsf{false} \quad (i \ne j)$$ -/
theorem lpre_cons_ne {i j : Nat} (h : i ≠ j) (a b : List Nat) : lpre (i :: a) (j :: b) = false := by
  simp [lpre, h]

/-- $$\neg\,\mathrm{overlapH}_{H,A}(p, q) \wedge i \ne j \implies \neg\,\mathrm{overlapPl}\bigl(p[\sigma_i], q[\sigma_j]\bigr)$$ -/
theorem overlapPl_inst {H A i j : Nat} (hij : i ≠ j) {p q : Pl} (h : overlapH H A p q = false) :
    overlapPl (subst (itemσ H A i) p) (subst (itemσ H A j) q) = false := by
  obtain ⟨p1, p2⟩ := p
  obtain ⟨q1, q2⟩ := q
  simp only [overlapH] at h
  by_cases hp : p1 = H <;> by_cases hq : q1 = H
  · simp [overlapPl, pre, subst, itemσ, hp, hq, lpre_cons_ne hij, lpre_cons_ne (Ne.symm hij)]
  · simp only [hp, hq, if_true, if_false, beq_eq_false_iff_ne] at h
    have : A ≠ q1 := fun e => h e.symm
    simp [overlapPl, pre, subst, itemσ, hp, hq, this, Ne.symm this]
  · simp only [hp, hq, if_true, if_false, beq_eq_false_iff_ne] at h
    have : A ≠ p1 := fun e => h e.symm
    simp [overlapPl, pre, subst, itemσ, hp, hq, this, Ne.symm this]
  · simp only [hp, hq, if_false] at h
    simpa [subst, itemσ, hp, hq] using h

/-- No place of `ws` may overlap a place of `ts` in two different items' copies. -/
def apartH (H A : Nat) (ws ts : List Pl) : Bool := ws.all fun p => ts.all fun q => !overlapH H A p q

/-- $$\mathrm{apartH}_{H,A}(ws, ts) \wedge i \ne j \implies \mathrm{apartB}\bigl(ws[\sigma_i], ts[\sigma_j]\bigr)$$ -/
theorem apartB_inst {H A i j : Nat} (hij : i ≠ j) {ws ts : List Pl} (h : apartH H A ws ts = true) :
    apartB (ws.map (subst (itemσ H A i))) (ts.map (subst (itemσ H A j))) = true := by
  simp only [apartB, List.all_map, List.all_eq_true, Function.comp, Bool.not_eq_true']
  intro p hp q hq
  have := List.all_eq_true.1 (List.all_eq_true.1 h p hp) q hq
  simp only [Bool.not_eq_true'] at this
  exact overlapPl_inst hij this

/-- Two template statements whose copies for two different items have disjoint footprints. -/
def disjointH (S : Nat → Fp) (H A : Nat) (a b : Stmt) : Bool :=
  apartH H A (fp S a).2 (touched S b) && apartH H A (fp S b).2 (touched S a)

/-- $$T_S(s[\sigma]) = T_S(s)[\sigma]$$ -/
theorem touched_subst (S : Nat → Fp) (σ : Nat → Pl) (s : Stmt) :
    touched S (s.subst σ) = (touched S s).map (subst σ) := by
  simp [touched, fp_subst]

/-- $$\mathrm{disjointH}_S(a, b) \wedge i \ne j \implies \mathrm{Disjoint}_S\bigl(a_i, b_j\bigr)$$ -/
theorem disjoint_inst {S : Nat → Fp} {H A : Nat} {a b : Stmt} (h : disjointH S H A a b = true)
    {i j : Nat} (hij : i ≠ j) : Disjoint S (a.inst H A i) (b.inst H A j) := by
  apply disjoint_of_disjointB
  simp only [disjointH, Bool.and_eq_true] at h
  simp only [disjointB, Stmt.inst, touched_subst, fp_subst, Bool.and_eq_true]
  exact ⟨apartB_inst hij h.1, apartB_inst (Ne.symm hij) h.2⟩

/-- The loop's premise, decided: for each pair of blocks the certificate lets move past each
other, the template statements' copies for different items are disjoint. `pre`, `rest` and
`carried` are an item's prefix, rest and carried part as compiled (`.nop` for none). -/
def loopHindB (S : Nat → Fp) (c : LoopCert) (H A : Nat) (pre rest carried : Stmt) : Bool :=
  (!c.pp || disjointH S H A pre pre) && (!c.rp || disjointH S H A rest pre) &&
  (!c.pc || disjointH S H A pre carried) && (!c.rc || disjointH S H A rest carried)

/-- $$\mathrm{loopHindB} = \mathsf{true} \implies \mathrm{LoopRegion.hind}$$ for the copies `[pre_i]`, `[rest_i]`, `[carried_i]`, in `memSys`. -/
theorem hind_of_loopHindB {S : Nat → Fp} {P : Nat → Stmt} {hv : Valid S P} {n : Nat}
    {c : LoopCert} {H A : Nat} {pre rest carried : Stmt}
    (h : loopHindB S c H A pre rest carried = true) :
    ∀ i j, i ≠ j →
      (c.pp = true → ∀ x ∈ [pre.inst H A i], ∀ y ∈ [pre.inst H A j], (SysInv.ofSys (memSys hv n)).Ind x y) ∧
      (c.rp = true → ∀ x ∈ [rest.inst H A i], ∀ y ∈ [pre.inst H A j], (SysInv.ofSys (memSys hv n)).Ind x y) ∧
      (c.pc = true → ∀ x ∈ [pre.inst H A i], ∀ y ∈ [carried.inst H A j], (SysInv.ofSys (memSys hv n)).Ind x y) ∧
      (c.rc = true → ∀ x ∈ [rest.inst H A i], ∀ y ∈ [carried.inst H A j], (SysInv.ofSys (memSys hv n)).Ind x y) := by
  intro i j hij
  simp only [loopHindB, Bool.and_eq_true, Bool.or_eq_true, Bool.not_eq_true'] at h
  obtain ⟨⟨⟨hpp, hrp⟩, hpc⟩, hrc⟩ := h
  have pick : ∀ {f : Bool} {a b : Stmt}, (f = false ∨ disjointH S H A a b = true) → f = true →
      ∀ x ∈ [a.inst H A i], ∀ y ∈ [b.inst H A j], (SysInv.ofSys (memSys hv n)).Ind x y := by
    intro f a b hf hf' x hx y hy
    rcases hf with hf | hd
    · simp [hf] at hf'
    · simp only [List.mem_singleton] at hx hy
      subst hx hy
      exact disjoint_inst hd hij
  exact ⟨pick hpp, pick hrp, pick hpc, pick hrc⟩

/-- A prefetched loop of compiled statements as a step of psync's lane: the certificate's check
and the decided footprint premise are all it needs. -/
def _root_.PsyncLoop.LoopRegion.ofStmts {S : Nat → Fp} {P : Nat → Stmt} (hv : Valid S P) (n : Nat)
    (c : LoopCert) (H A : Nat) (pre rest carried : Stmt) (count : Mem → Nat)
    (hh : loopHindB S c H A pre rest carried = true) (hc : checkLoop c = true) :
    LoopRegion (SysInv.ofSys (memSys hv n)) where
  cert := c
  count := count
  c i := [carried.inst H A i]
  p i := [pre.inst H A i]
  r i := [rest.inst H A i]
  hind := hind_of_loopHindB hh
  hc := hc

/-! ## Checks against wrong bodies

The prefix reads the item and writes a result under it (`_3.1`); the rest adds that result into a
total `_7`. Two items' prefixes are apart; two items' rests are not (both write the total, which
is why a rest runs in item order); a prefix that writes the collection itself is refused. -/

/-- No calls: the summaries are unused. -/
def noCalls : Nat → Fp := fun _ => ([], [])

/-- The item is local 3, the collection local 2. -/
def exItem : Nat := 3
def exColl : Nat := 2

/-- `_3.1 = _3.0 + 1`: reads the item, writes into the item. -/
def exPre : Stmt := .assign (exItem, [1]) (fun a b => a + b) (.place (exItem, [0])) (.const 1)
/-- `_7 = _7 + _3.1`: reads the item's result into a total. -/
def exRest : Stmt := .assign (7, []) (fun a b => a + b) (.place (7, [])) (.place (exItem, [1]))

/-- $$\mathrm{disjointH}(\mathit{pre}, \mathit{pre})$$: two items' prefixes touch their own items. -/
theorem exPre_apart : disjointH noCalls exItem exColl exPre exPre = true := by decide

/-- $$\neg\,\mathrm{disjointH}(\mathit{rest}, \mathit{rest})$$: two items' rests both write the total. -/
theorem exRest_shared : disjointH noCalls exItem exColl exRest exRest = false := by decide

/-- $$\neg\,\mathrm{disjointH}(\mathit{pre}', \mathit{pre}')$$: a prefix that writes the collection itself is refused. -/
theorem exPre_writes_collection :
    disjointH noCalls exItem exColl
      (.assign (exColl, []) (fun a b => a + b) (.place (exItem, [0])) (.const 1))
      exPre = false := by decide

end PsyncFootprint
