import Footprint
import LoopRegion

/-!
# A loop's footprint premise, decided against real statements

`LoopRegion.hind` is the premise of a prefetched loop: for two *different* items, the blocks the
certificate lets move past each other are independent. For a region, `Footprint.lean` decides the
same kind of premise against compiled statements (`hindB`). A loop needs one more idea, because
its items are unboundedly many: the body is compiled once, and each item runs a copy of it.

**The item.** In the compiled body, the item is a local `H`. Item `i`'s copy of a statement is the
statement with `H` read as element `i` of the collection `A` (`itemσ`: the place `_H.f` becomes
`_A[i].f`), and each local `Ls` bound inside the body read as item `i`'s own copy of it: the
generated code runs each item's prefix in a future of its own. Every other local is left as it is. Two different items' copies then touch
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

/-- The locals that are item `i`'s own: the item `H`, and the locals `Ls` bound inside the body
(each item's prefix runs in a future of its own, with its own locals). -/
def idx (Ls : List Nat) (H k : Nat) : Bool := k == H || Ls.contains k

/-- Where an item's own local lives: the item in the collection `A`, a body local in itself. -/
def base (H A k : Nat) : Nat := if k = H then A else k

/-- Item `i`'s reading of local `k`: the item `H` is element `i` of the collection `A`, a local
bound in the body is item `i`'s copy of it, and every other local is itself. -/
def itemσ (Ls : List Nat) (H A i : Nat) (k : Nat) : Pl :=
  if idx Ls H k then (base H A k, [i]) else (k, [])

/-- Item `i`'s copy of a statement. -/
def Stmt.inst (Ls : List Nat) (H A i : Nat) (s : Stmt) : Stmt := s.subst (itemσ Ls H A i)

/-- Two places of the template body may overlap in two different items' copies: two items' own
places never do; an item's own place overlaps a shared place of the same local (the collection,
for the item); shared places overlap as usual. -/
def overlapH (Ls : List Nat) (H A : Nat) (p q : Pl) : Bool :=
  if idx Ls H p.1 then (if idx Ls H q.1 then false else q.1 == base H A p.1)
  else if idx Ls H q.1 then p.1 == base H A q.1
  else overlapPl p q

/-- $$\mathrm{lpre}(i :: a,\ j :: b) = \mathsf{false} \quad (i \ne j)$$ -/
theorem lpre_cons_ne {i j : Nat} (h : i ≠ j) (a b : List Nat) : lpre (i :: a) (j :: b) = false := by
  simp [lpre, h]

/-- $$\neg\,\mathrm{overlapH}(p, q) \wedge i \ne j \implies \neg\,\mathrm{overlapPl}\bigl(p[\sigma_i], q[\sigma_j]\bigr)$$ -/
theorem overlapPl_inst {Ls : List Nat} {H A i j : Nat} (hij : i ≠ j) {p q : Pl}
    (h : overlapH Ls H A p q = false) :
    overlapPl (subst (itemσ Ls H A i) p) (subst (itemσ Ls H A j) q) = false := by
  obtain ⟨p1, p2⟩ := p
  obtain ⟨q1, q2⟩ := q
  simp only [overlapH] at h
  cases hp : idx Ls H p1 <;> cases hq : idx Ls H q1
  · simp only [hp, hq, Bool.false_eq_true, if_false] at h
    simpa [subst, itemσ, hp, hq] using h
  · simp only [hp, hq, Bool.false_eq_true, if_true, if_false, beq_eq_false_iff_ne] at h
    simp [overlapPl, pre, subst, itemσ, hp, hq, h, Ne.symm h]
  · simp only [hp, hq, Bool.false_eq_true, if_true, if_false, beq_eq_false_iff_ne] at h
    simp [overlapPl, pre, subst, itemσ, hp, hq, h, Ne.symm h]
  · by_cases e : base H A p1 = base H A q1
    · simp [overlapPl, pre, subst, itemσ, hp, hq, e, lpre_cons_ne hij, lpre_cons_ne (Ne.symm hij)]
    · simp [overlapPl, pre, subst, itemσ, hp, hq, e, Ne.symm e]

/-- No place of `ws` may overlap a place of `ts` in two different items' copies. -/
def apartH (Ls : List Nat) (H A : Nat) (ws ts : List Pl) : Bool := ws.all fun p => ts.all fun q => !overlapH Ls H A p q

/-- $$\mathrm{apartH}_{H,A}(ws, ts) \wedge i \ne j \implies \mathrm{apartB}\bigl(ws[\sigma_i], ts[\sigma_j]\bigr)$$ -/
theorem apartB_inst {Ls : List Nat} {H A i j : Nat} (hij : i ≠ j) {ws ts : List Pl}
    (h : apartH Ls H A ws ts = true) :
    apartB (ws.map (subst (itemσ Ls H A i))) (ts.map (subst (itemσ Ls H A j))) = true := by
  simp only [apartB, List.all_map, List.all_eq_true, Function.comp, Bool.not_eq_true']
  intro p hp q hq
  have := List.all_eq_true.1 (List.all_eq_true.1 h p hp) q hq
  simp only [Bool.not_eq_true'] at this
  exact overlapPl_inst hij this

/-- Two template statements whose copies for two different items have disjoint footprints. -/
def disjointH (S : Nat → Fp) (Ls : List Nat) (H A : Nat) (a b : Stmt) : Bool :=
  apartH Ls H A (fp S a).2 (touched S b) && apartH Ls H A (fp S b).2 (touched S a)

/-- $$T_S(s[\sigma]) = T_S(s)[\sigma]$$ -/
theorem touched_subst (S : Nat → Fp) (σ : Nat → Pl) (s : Stmt) :
    touched S (s.subst σ) = (touched S s).map (subst σ) := by
  simp [touched, fp_subst]

/-- $$\mathrm{disjointH}_S(a, b) \wedge i \ne j \implies \mathrm{Disjoint}_S\bigl(a_i, b_j\bigr)$$ -/
theorem disjoint_inst {S : Nat → Fp} {Ls : List Nat} {H A : Nat} {a b : Stmt}
    (h : disjointH S Ls H A a b = true) {i j : Nat} (hij : i ≠ j) :
    Disjoint S (a.inst Ls H A i) (b.inst Ls H A j) := by
  apply disjoint_of_disjointB
  simp only [disjointH, Bool.and_eq_true] at h
  simp only [disjointB, Stmt.inst, touched_subst, fp_subst, Bool.and_eq_true]
  exact ⟨apartB_inst hij h.1, apartB_inst (Ne.symm hij) h.2⟩

/-- The loop's premise, decided: for each pair of blocks the certificate lets move past each
other, the template statements' copies for different items are disjoint. `pre`, `rest` and
`carried` are an item's prefix, rest and carried part as compiled (`.nop` for none). -/
def loopHindB (S : Nat → Fp) (c : LoopCert) (Ls : List Nat) (H A : Nat) (pre rest carried : Stmt) : Bool :=
  (!c.pp || disjointH S Ls H A pre pre) && (!c.rp || disjointH S Ls H A rest pre) &&
  (!c.pc || disjointH S Ls H A pre carried) && (!c.rc || disjointH S Ls H A rest carried)

/-- $$\mathrm{loopHindB} = \mathsf{true} \implies \mathrm{LoopRegion.hind}$$ for the copies `[pre_i]`, `[rest_i]`, `[carried_i]`, in `memSys`. -/
theorem hind_of_loopHindB {S : Nat → Fp} {P : Nat → Stmt} {hv : Valid S P} {n : Nat}
    {c : LoopCert} {Ls : List Nat} {H A : Nat} {pre rest carried : Stmt}
    (h : loopHindB S c Ls H A pre rest carried = true) :
    ∀ i j, i ≠ j →
      (c.pp = true → ∀ x ∈ [pre.inst Ls H A i], ∀ y ∈ [pre.inst Ls H A j], (SysInv.ofSys (memSys hv n)).Ind x y) ∧
      (c.rp = true → ∀ x ∈ [rest.inst Ls H A i], ∀ y ∈ [pre.inst Ls H A j], (SysInv.ofSys (memSys hv n)).Ind x y) ∧
      (c.pc = true → ∀ x ∈ [pre.inst Ls H A i], ∀ y ∈ [carried.inst Ls H A j], (SysInv.ofSys (memSys hv n)).Ind x y) ∧
      (c.rc = true → ∀ x ∈ [rest.inst Ls H A i], ∀ y ∈ [carried.inst Ls H A j], (SysInv.ofSys (memSys hv n)).Ind x y) := by
  intro i j hij
  simp only [loopHindB, Bool.and_eq_true, Bool.or_eq_true, Bool.not_eq_true'] at h
  obtain ⟨⟨⟨hpp, hrp⟩, hpc⟩, hrc⟩ := h
  have pick : ∀ {f : Bool} {a b : Stmt}, (f = false ∨ disjointH S Ls H A a b = true) → f = true →
      ∀ x ∈ [a.inst Ls H A i], ∀ y ∈ [b.inst Ls H A j], (SysInv.ofSys (memSys hv n)).Ind x y := by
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
    (c : LoopCert) (Ls : List Nat) (H A : Nat) (pre rest carried : Stmt) (count : Mem → Nat)
    (hh : loopHindB S c Ls H A pre rest carried = true) (hc : checkLoop c = true) :
    LoopRegion (SysInv.ofSys (memSys hv n)) where
  cert := c
  count := count
  c i := [carried.inst Ls H A i]
  p i := [pre.inst Ls H A i]
  r i := [rest.inst Ls H A i]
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
theorem exPre_apart : disjointH noCalls [] exItem exColl exPre exPre = true := by decide

/-- $$\neg\,\mathrm{disjointH}(\mathit{rest}, \mathit{rest})$$: two items' rests both write the total. -/
theorem exRest_shared : disjointH noCalls [] exItem exColl exRest exRest = false := by decide

/-- $$\neg\,\mathrm{disjointH}(\mathit{pre}', \mathit{pre}')$$: a prefix that writes the collection itself is refused. -/
theorem exPre_writes_collection :
    disjointH noCalls [] exItem exColl
      (.assign (exColl, []) (fun a b => a + b) (.place (exItem, [0])) (.const 1))
      exPre = false := by decide

/-- `_5 = _3.0`, then `_3.1 = _5 + 1`: a temporary bound inside the body. -/
def exTemp : Stmt :=
  .seq (.assign (5, []) (fun a _ => a) (.place (exItem, [0])) (.const 0))
    (.assign (exItem, [1]) (fun a b => a + b) (.place (5, [])) (.const 1))

/-- $$\mathrm{disjointH}_{[5]}(\mathit{tmp}, \mathit{tmp})$$: each item's prefix has its own temporary. -/
theorem exTemp_apart : disjointH noCalls [5] exItem exColl exTemp exTemp = true := by decide

/-- $$\neg\,\mathrm{disjointH}_{[\,]}(\mathit{tmp}, \mathit{tmp})$$: shared, the temporary would be written by two items. -/
theorem exTemp_shared : disjointH noCalls [] exItem exColl exTemp exTemp = false := by decide

/-! ## The prefetch-conflict mutant (BRIEF step 4)

The rewrite issues item `i+1`'s prefix before item `i`'s rest. That is sound only when
`writes(rest_i) ∩ reads(pre_{i+1}) = ∅`, the `rp` pair of `loopHindB`. The mutant prefix reads the
total `_7` that every rest writes, so item `i+1` would prefetch a stale total. The check refuses
it, and the control (the same rest against `exPre`) is accepted. -/

/-- `_3.1 = _7 + _3.0`: a prefix that reads the running total. -/
def exPreReadsTotal : Stmt :=
  .assign (exItem, [1]) (fun a b => a + b) (.place (7, [])) (.place (exItem, [0]))

/-- $$\mathrm{disjointH}(\mathit{rest}, \mathit{pre})$$: the control; the rest's total is not read by a prefix. -/
theorem exRest_pre_apart : disjointH noCalls [] exItem exColl exRest exPre = true := by decide

/-- $$\neg\,\mathrm{disjointH}(\mathit{rest}, \mathit{pre}')$$: the rest writes what the next prefix reads. -/
theorem exRest_preReadsTotal_refused :
    disjointH noCalls [] exItem exColl exRest exPreReadsTotal = false := by decide

/-- $$c.\mathit{rp} \implies \neg\,\mathrm{loopHindB}$$: no certificate that lets rests pass prefixes
admits the mutant, whatever its other pairs say. -/
theorem loopHindB_refuses_prefetch_conflict (c : LoopCert) (hrp : c.rp = true) (carried : Stmt) :
    loopHindB noCalls c [] exItem exColl exPreReadsTotal exRest carried = false := by
  simp [loopHindB, hrp, exRest_preReadsTotal_refused]

/-! ### The refusal is not vacuous: a stale total, executed

The Boolean refusal says the footprints meet; here the two schedules are run on one store and
give different results. Item 0's result `_2[0].1` is 5, item 1's input `_2[1].0` is 10, the
total starts at 0. In item order, `rest_0` adds 5 to the total and `pre_1` then reads 5, so item
1's result is 15; prefetched, `pre_1` reads the stale total 0, so it is 10. With the control
prefix `exPre`, the two schedules agree. Scope: one store, one pair of items, fuel 1. -/

/-- No callees. -/
def noBodies : Nat → Stmt := fun _ => .nop

/-- Item 0's result is 5, item 1's input is 10, everything else (the total `_7`) is 0. -/
def exMem : Mem := fun p => if p = (exColl, [0, 1]) then 5 else if p = (exColl, [1, 0]) then 10 else 0

/-- Item `i`'s copy of a template statement, with no body locals. -/
def exInst (i : Nat) (s : Stmt) : Stmt := Stmt.inst [] exItem exColl i s

/-- In item order (`rest_0`, then `pre_1`), item 1's result `_2[1].1` is 15. -/
theorem exStale_inOrder :
    exec noBodies 1 (exInst 1 exPreReadsTotal) (exec noBodies 1 (exInst 0 exRest) exMem)
      (exColl, [1, 1]) = 15 := by decide

/-- Prefetched (`pre_1`, then `rest_0`), item 1's result is 10: the stale total. -/
theorem exStale_prefetched :
    exec noBodies 1 (exInst 0 exRest) (exec noBodies 1 (exInst 1 exPreReadsTotal) exMem)
      (exColl, [1, 1]) = 10 := by decide

/-- $$\mathrm{exec}(\mathit{pre}'_1, \mathrm{exec}(\mathit{rest}_0, m)) \ne \mathrm{exec}(\mathit{rest}_0, \mathrm{exec}(\mathit{pre}'_1, m))$$
at item 1's result: the mutant's prefetch changes what the loop computes. -/
theorem exStale_witness :
    exec noBodies 1 (exInst 1 exPreReadsTotal) (exec noBodies 1 (exInst 0 exRest) exMem)
      (exColl, [1, 1]) ≠
    exec noBodies 1 (exInst 0 exRest) (exec noBodies 1 (exInst 1 exPreReadsTotal) exMem)
      (exColl, [1, 1]) := by
  rw [exStale_inOrder, exStale_prefetched]; decide

/-- The control: with `exPre`, both schedules give item 1's result the same value on this store. -/
theorem exPre_schedules_agree :
    exec noBodies 1 (exInst 1 exPre) (exec noBodies 1 (exInst 0 exRest) exMem) (exColl, [1, 1]) =
    exec noBodies 1 (exInst 0 exRest) (exec noBodies 1 (exInst 1 exPre) exMem) (exColl, [1, 1]) := by
  decide

#print axioms exStale_witness
#print axioms exPre_schedules_agree

/-! ## Keys that depend on the item

A loop often writes a service at a key that is the item itself: `put_blob(upload)`,
`write_data(table_name, ..)`. Different items have different keys (premise P3a, which the
generated code checks at run time where it can compare them), but the key is not a local, so
`itemσ` cannot express it. In the template body, the segment `K` in a path stands for *the item's
key*, and item `i`'s copy reads it as `K + 1 + i` (`segK`). Two items' keys never meet; the whole
service, a prefix of every key, still overlaps each; a constant key may equal any item's key
(`eqK`). The summaries of called functions must not use the segment `K` (`NoKey`), which the
generated files decide. -/

/-- Item `i`'s reading of a path segment: the key mark `K` is item `i`'s key. -/
def segK (K i n : Nat) : Nat := if n = K then K + 1 + i else n

/-- Item `i`'s reading of a place's keys. -/
def keyPl (K i : Nat) (p : Pl) : Pl := (p.1, p.2.map (segK K i))

def Op.keyed (K i : Nat) : Op → Op
  | .place p => .place (keyPl K i p)
  | .const v => .const v

/-- Item `i`'s reading of a statement's keys. -/
def Stmt.keyed (K i : Nat) : Stmt → Stmt
  | .nop => .nop
  | .assign d f a b => .assign (keyPl K i d) f (a.keyed K i) (b.keyed K i)
  | .move d s => .move (keyPl K i d) (keyPl K i s)
  | .seq a b => .seq (a.keyed K i) (b.keyed K i)
  | .ite c t e => .ite (keyPl K i c) (t.keyed K i) (e.keyed K i)
  | .while c b => .while (keyPl K i c) (b.keyed K i)
  | .call g τ => .call g (fun k => keyPl K i (τ k))

/-- A summary that does not use the key mark. -/
def NoKey (K : Nat) (f : Fp) : Prop := ∀ p ∈ f.1 ++ f.2, K ∉ p.2

/-- $$K \notin l \implies l[\mathrm{seg}_i] = l$$ -/
theorem map_segK_of_not_mem {K i : Nat} : ∀ {l : List Nat}, K ∉ l → l.map (segK K i) = l
  | [], _ => rfl
  | a :: l, h => by
    have ha : a ≠ K := fun e => h (e ▸ List.mem_cons_self ..)
    have hl : K ∉ l := fun m => h (List.mem_cons_of_mem _ m)
    simp [segK, ha, map_segK_of_not_mem hl]

/-- $$K \notin p_2 \implies \mathrm{key}_i(p[\tau]) = p[\mathrm{key}_i \circ \tau]$$ -/
theorem keyPl_subst {K i : Nat} {τ : Nat → Pl} {p : Pl} (h : K ∉ p.2) :
    keyPl K i (subst τ p) = subst (fun k => keyPl K i (τ k)) p := by
  simp [keyPl, subst, map_segK_of_not_mem h]

/-- $$R(o_i) = R(o)[\mathrm{key}_i]$$ -/
theorem Op.reads_keyed (K i : Nat) (o : Op) : (o.keyed K i).reads = o.reads.map (keyPl K i) := by
  cases o <;> rfl

/-- $$(\forall f,\ \mathrm{NoKey}_K(S_f)) \implies \mathrm{fp}_S(s_i) = \mathrm{fp}_S(s)[\mathrm{key}_i]$$ -/
theorem fp_keyed {S : Nat → Fp} {K i : Nat} (hS : ∀ f, NoKey K (S f)) :
    ∀ s : Stmt, fp S (s.keyed K i) = ((fp S s).1.map (keyPl K i), (fp S s).2.map (keyPl K i))
  | .nop => rfl
  | .assign d f a b => by simp [Stmt.keyed, fp, Op.reads_keyed]
  | .move d s => rfl
  | .seq a b => by simp [Stmt.keyed, fp, fp_keyed hS a, fp_keyed hS b]
  | .ite c t e => by simp [Stmt.keyed, fp, fp_keyed hS t, fp_keyed hS e]
  | .while c b => by simp [Stmt.keyed, fp, fp_keyed hS b]
  | .call g τ => by
    simp only [Stmt.keyed, fp, List.map_map, Prod.mk.injEq]
    constructor <;> refine List.map_congr_left fun p hp => ?_ <;> simp only [Function.comp]
    · exact (keyPl_subst (hS g p (List.mem_append_left _ hp))).symm
    · exact (keyPl_subst (hS g p (List.mem_append_right _ hp))).symm

/-- Two template segments may be equal in two different items' copies. -/
def eqK (K a b : Nat) : Bool := if a = K then (if b = K then false else true) else if b = K then true else a == b

/-- `lpre`, for two different items' copies of two template paths. -/
def lpreK (K : Nat) : List Nat → List Nat → Bool
  | [], _ => true
  | _ :: _, [] => false
  | a :: as, b :: bs => eqK K a b && lpreK K as bs

/-- $$i \ne j \wedge \mathrm{lpre}(a[\mathrm{seg}_i], b[\mathrm{seg}_j]) \implies \mathrm{lpreK}(a, b)$$ -/
theorem lpreK_of {K i j : Nat} (hij : i ≠ j) :
    ∀ as bs : List Nat, lpre (as.map (segK K i)) (bs.map (segK K j)) = true → lpreK K as bs = true
  | [], _, _ => rfl
  | _ :: _, [], h => by simp [lpre] at h
  | a :: as, b :: bs, h => by
    simp only [List.map_cons, lpre, Bool.and_eq_true, beq_iff_eq] at h
    simp only [lpreK, Bool.and_eq_true]
    refine ⟨?_, lpreK_of hij as bs h.2⟩
    have e := h.1
    simp only [segK] at e
    by_cases ha : a = K <;> by_cases hb : b = K <;> simp [ha, hb, eqK] at e ⊢
    · omega
    · exact e

/-- Two template places may overlap in two different items' copies, keys included. -/
def overlapK (Ls : List Nat) (H A K : Nat) (p q : Pl) : Bool :=
  if idx Ls H p.1 then (if idx Ls H q.1 then false else q.1 == base H A p.1)
  else if idx Ls H q.1 then p.1 == base H A q.1
  else p.1 == q.1 && (lpreK K p.2 q.2 || lpreK K q.2 p.2)

/-- Item `i`'s copy of a statement, keys included. -/
def Stmt.instK (Ls : List Nat) (H A K i : Nat) (s : Stmt) : Stmt := (s.keyed K i).inst Ls H A i

/-- Item `i`'s copy of a place. -/
def plK (Ls : List Nat) (H A K i : Nat) (p : Pl) : Pl := subst (itemσ Ls H A i) (keyPl K i p)

/-- $$\neg\,\mathrm{overlapK}(p, q) \wedge i \ne j \implies \neg\,\mathrm{overlapPl}(p_i, q_j)$$ -/
theorem overlapPl_instK {Ls : List Nat} {H A K i j : Nat} (hij : i ≠ j) {p q : Pl}
    (h : overlapK Ls H A K p q = false) :
    overlapPl (plK Ls H A K i p) (plK Ls H A K j q) = false := by
  obtain ⟨p1, p2⟩ := p
  obtain ⟨q1, q2⟩ := q
  simp only [overlapK] at h
  cases hp : idx Ls H p1 <;> cases hq : idx Ls H q1
  · simp only [hp, hq, Bool.false_eq_true, if_false, Bool.and_eq_false_iff, Bool.or_eq_false_iff,
      beq_eq_false_iff_ne] at h
    simp only [plK, overlapPl, pre, subst, keyPl, itemσ, hp, hq, Bool.false_eq_true, if_false,
      List.nil_append, Bool.or_eq_false_iff, Bool.and_eq_false_iff, beq_eq_false_iff_ne]
    rcases h with h | ⟨h1, h2⟩
    · exact ⟨Or.inl h, Or.inl (Ne.symm h)⟩
    · refine ⟨Or.inr ?_, Or.inr ?_⟩
      · cases e : lpre (p2.map (segK K i)) (q2.map (segK K j))
        · rfl
        · rw [lpreK_of hij p2 q2 e] at h1; cases h1
      · cases e : lpre (q2.map (segK K j)) (p2.map (segK K i))
        · rfl
        · rw [lpreK_of (Ne.symm hij) q2 p2 e] at h2; cases h2
  · simp only [hp, hq, Bool.false_eq_true, if_true, if_false, beq_eq_false_iff_ne] at h
    simp [plK, overlapPl, pre, subst, keyPl, itemσ, hp, hq, h, Ne.symm h]
  · simp only [hp, hq, Bool.false_eq_true, if_true, if_false, beq_eq_false_iff_ne] at h
    simp [plK, overlapPl, pre, subst, keyPl, itemσ, hp, hq, h, Ne.symm h]
  · by_cases e : base H A p1 = base H A q1
    · simp [plK, overlapPl, pre, subst, keyPl, itemσ, hp, hq, e, lpre_cons_ne hij,
        lpre_cons_ne (Ne.symm hij)]
    · simp [plK, overlapPl, pre, subst, keyPl, itemσ, hp, hq, e, Ne.symm e]

/-- No place of `ws` may overlap a place of `ts` in two different items' copies, keys included. -/
def apartK (Ls : List Nat) (H A K : Nat) (ws ts : List Pl) : Bool :=
  ws.all fun p => ts.all fun q => !overlapK Ls H A K p q

/-- $$\mathrm{apartK}(ws, ts) \wedge i \ne j \implies \mathrm{apartB}(ws_i, ts_j)$$ -/
theorem apartB_instK {Ls : List Nat} {H A K i j : Nat} (hij : i ≠ j) {ws ts : List Pl}
    (h : apartK Ls H A K ws ts = true) :
    apartB (ws.map (plK Ls H A K i)) (ts.map (plK Ls H A K j)) = true := by
  simp only [apartB, List.all_map, List.all_eq_true, Function.comp, Bool.not_eq_true']
  intro p hp q hq
  have := List.all_eq_true.1 (List.all_eq_true.1 h p hp) q hq
  simp only [Bool.not_eq_true'] at this
  exact overlapPl_instK hij this

/-- Two template statements whose copies for two different items have disjoint footprints, keys
included. -/
def disjointK (S : Nat → Fp) (Ls : List Nat) (H A K : Nat) (a b : Stmt) : Bool :=
  apartK Ls H A K (fp S a).2 (touched S b) && apartK Ls H A K (fp S b).2 (touched S a)

/-- $$\mathrm{fp}_S(s_i) = \mathrm{fp}_S(s)[\mathrm{pl}_i]$$ -/
theorem fp_instK {S : Nat → Fp} {Ls : List Nat} {H A K i : Nat} (hS : ∀ f, NoKey K (S f)) (s : Stmt) :
    fp S (s.instK Ls H A K i) = ((fp S s).1.map (plK Ls H A K i), (fp S s).2.map (plK Ls H A K i)) := by
  simp [Stmt.instK, Stmt.inst, fp_subst, fp_keyed hS, List.map_map, Function.comp_def, plK]

/-- $$\mathrm{disjointK}_S(a, b) \wedge i \ne j \implies \mathrm{Disjoint}_S(a_i, b_j)$$ -/
theorem disjoint_instK {S : Nat → Fp} {Ls : List Nat} {H A K : Nat} (hS : ∀ f, NoKey K (S f))
    {a b : Stmt} (h : disjointK S Ls H A K a b = true) {i j : Nat} (hij : i ≠ j) :
    Disjoint S (a.instK Ls H A K i) (b.instK Ls H A K j) := by
  apply disjoint_of_disjointB
  simp only [disjointK, Bool.and_eq_true] at h
  simp only [disjointB, touched, fp_instK hS, Bool.and_eq_true, ← List.map_append]
  exact ⟨apartB_instK hij h.1, apartB_instK (Ne.symm hij) h.2⟩

/-- The loop's premise, decided, keys included. -/
def loopHindK (S : Nat → Fp) (c : LoopCert) (Ls : List Nat) (H A K : Nat) (pre rest carried : Stmt) : Bool :=
  (!c.pp || disjointK S Ls H A K pre pre) && (!c.rp || disjointK S Ls H A K rest pre) &&
  (!c.pc || disjointK S Ls H A K pre carried) && (!c.rc || disjointK S Ls H A K rest carried)

/-- $$\mathrm{loopHindK} = \mathsf{true} \implies \mathrm{LoopRegion.hind}$$, for summaries without the key mark. -/
theorem hind_of_loopHindK {S : Nat → Fp} {P : Nat → Stmt} {hv : Valid S P} {n : Nat}
    {c : LoopCert} {Ls : List Nat} {H A K : Nat} {pre rest carried : Stmt}
    (hS : ∀ f, NoKey K (S f)) (h : loopHindK S c Ls H A K pre rest carried = true) :
    ∀ i j, i ≠ j →
      (c.pp = true → ∀ x ∈ [pre.instK Ls H A K i], ∀ y ∈ [pre.instK Ls H A K j], (SysInv.ofSys (memSys hv n)).Ind x y) ∧
      (c.rp = true → ∀ x ∈ [rest.instK Ls H A K i], ∀ y ∈ [pre.instK Ls H A K j], (SysInv.ofSys (memSys hv n)).Ind x y) ∧
      (c.pc = true → ∀ x ∈ [pre.instK Ls H A K i], ∀ y ∈ [carried.instK Ls H A K j], (SysInv.ofSys (memSys hv n)).Ind x y) ∧
      (c.rc = true → ∀ x ∈ [rest.instK Ls H A K i], ∀ y ∈ [carried.instK Ls H A K j], (SysInv.ofSys (memSys hv n)).Ind x y) := by
  intro i j hij
  simp only [loopHindK, Bool.and_eq_true, Bool.or_eq_true, Bool.not_eq_true'] at h
  obtain ⟨⟨⟨hpp, hrp⟩, hpc⟩, hrc⟩ := h
  have pick : ∀ {f : Bool} {a b : Stmt}, (f = false ∨ disjointK S Ls H A K a b = true) → f = true →
      ∀ x ∈ [a.instK Ls H A K i], ∀ y ∈ [b.instK Ls H A K j], (SysInv.ofSys (memSys hv n)).Ind x y := by
    intro f a b hf hf' x hx y hy
    rcases hf with hf | hd
    · simp [hf] at hf'
    · simp only [List.mem_singleton] at hx hy
      subst hx hy
      exact disjoint_instK hS hd hij
  exact ⟨pick hpp, pick hrp, pick hpc, pick hrc⟩

/-- A prefetched loop of compiled statements whose writes are keyed by the item, as a step of
psync's lane. -/
def _root_.PsyncLoop.LoopRegion.ofStmtsK {S : Nat → Fp} {P : Nat → Stmt} (hv : Valid S P) (n : Nat)
    (c : LoopCert) (Ls : List Nat) (H A K : Nat) (pre rest carried : Stmt) (count : Mem → Nat)
    (hS : ∀ f, NoKey K (S f)) (hh : loopHindK S c Ls H A K pre rest carried = true)
    (hc : checkLoop c = true) : LoopRegion (SysInv.ofSys (memSys hv n)) where
  cert := c
  count := count
  c i := [carried.instK Ls H A K i]
  p i := [pre.instK Ls H A K i]
  r i := [rest.instK Ls H A K i]
  hind := hind_of_loopHindK hS hh
  hc := hc

/-- No summary of the program uses the key mark, decided. -/
def Program.noKeyB (p : Program) (K : Nat) : Bool :=
  p.fns.all fun e => (e.2.1 ++ e.2.2).all fun q => !q.2.contains K

/-- $$\mathrm{noKeyB}_K(p) = \mathsf{true} \implies \forall f,\ \mathrm{NoKey}_K(p.\mathrm{sum}\,f)$$ -/
theorem Program.noKey {p : Program} {K : Nat} (h : p.noKeyB K = true) : ∀ f, NoKey K (p.sum f) := by
  intro f q hq
  simp only [Program.sum, List.getD_eq_getElem?_getD] at hq
  cases e : p.fns[f]? with
  | none => simp [e] at hq
  | some x =>
    simp only [e, Option.getD_some] at hq
    have hx : x ∈ p.fns := List.mem_of_getElem? e
    have := List.all_eq_true.1 (List.all_eq_true.1 h x hx) q hq
    simpa using this

/-! ### Checks: keys -/

/-- `_9.0.K = _3.0`: each item writes the service `_9.0` at its own key. -/
def exKeyed : Stmt := .assign (9, [0, 100]) (fun a _ => a) (.place (exItem, [0])) (.const 0)

/-- $$\mathrm{disjointK}(\mathit{keyed}, \mathit{keyed})$$: two items' writes at their own keys are apart. -/
theorem exKeyed_apart : disjointK noCalls [] exItem exColl 100 exKeyed exKeyed = true := by decide

/-- $$\neg\,\mathrm{disjointK}$$: a read of the whole service overlaps every item's key. -/
theorem exKeyed_whole : disjointK noCalls [] exItem exColl 100 exKeyed
    (.assign (5, []) (fun a _ => a) (.place (9, [0])) (.const 0)) = false := by decide

/-- $$\neg\,\mathrm{disjointK}$$: a constant key may be some item's key. -/
theorem exKeyed_constant : disjointK noCalls [] exItem exColl 100 exKeyed
    (.assign (9, [0, 7]) (fun a _ => a) (.const 0) (.const 0)) = false := by decide

end PsyncFootprint
