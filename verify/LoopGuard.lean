import LoopLane
import LoopPerm

/-!
# A prefetch as a speculation, kept only if a guard agrees (P3, BRIEF item 4)

`LoopLane` uses the prefetched value `b i` unconditionally. That is correct only under the
macro's rule `indep`: no rest writes what a later prefix reads (`lane_needs_indep` is the mutant).

Here the prefetch is a **speculation**. At use, a guard recomputes the prefix on the current state
and compares: if it agrees, the prefetched value is used; if not, the speculation is discarded and
the recomputed value is used instead. The disagreement is the guard's *exit* to the slow path, in
the sense of Exits.lean: an outcome checked at use, not assumed.

* `guard_eq_spec`: the guarded step is the spec's step, for **every** loop and every buffer. No
  `indep`, no `Prefetched`. The guard alone makes speculation safe.
* `guardedLane`, `guarded_prefetch_correct`: the same fact as a `LaneInv` whose `Init` and `Inv` are `True`.
* `guard_agrees`: under `LoopLane`'s invariant (which `indep` keeps) the guard never fires, so the
  guarded step is psync's unguarded `modelStep`: the guard costs a check, never a re-read.
* `guard_fires_on_mutant`: on `lane_needs_indep`'s mutant the guard does fire at item 1, and the
  guarded run still equals the spec's, where the unguarded model's run does not.
* `guard_silent_model` (Exits-style replay): run the unguarded rewrite, record at each item whether
  the guard `fires`; if no recorded exit fires, the unguarded run = the spec's. No `indep`.
  `mutant_fires`: on the mutant the recorded exit fires at item 1.
* `indep_silent`, `indep_via_guard`: on loops the macro accepts (`indep`, prefetched start) the
  recorded guard never fires at any item `< n`, so the guard certificate is implied by the static
  rule: it accepts every loop the macro accepts, and also loops (the mutant's guarded run) it rejects.

Scope: a model. A real guard must recompute `f i s`, which costs the read that the prefetch was
meant to hide; it pays only if comparison is cheaper (e.g. a version number or the read set's
footprint). That the emitted Rust runs this is P5 (`gen_ok`), OPEN.
-/

namespace PsyncLoop

variable {Loc Val B : Type} [DecidableEq B]

/-- Guarded use: keep the prefetched value only if it agrees with the prefix on the current state. -/
def guardStep (n : Nat) (f : Nat → (Loc → Val) → B) (g : Nat → B → (Loc → Val) → (Loc → Val))
    (i : Nat) (w : (Loc → Val) × (Nat → B)) : (Loc → Val) × (Nat → B) :=
  if i < n then (g i (if w.2 i = f i w.1 then w.2 i else f i w.1) w.1, w.2) else w

/-- $$\mathrm{guardStep}_i(w) = \mathrm{specStep}_i(w)$$ for every loop and buffer. -/
theorem guard_eq_spec (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (i : Nat) (w : (Loc → Val) × (Nat → B)) :
    guardStep n f g i w = specStep n f g i w := by
  simp only [guardStep, specStep]
  split
  · split
    · rename_i h; rw [h]
    · rfl
  · rfl

/-- A loop under the guard: no footprints, no `indep`. -/
structure GCfg (Loc Val B : Type) where
  n : Nat
  f : Nat → (Loc → Val) → B
  g : Nat → B → (Loc → Val) → (Loc → Val)

/-- The guarded loop as a family lane: nothing to assume, nothing to keep. -/
def guardedLane (Loc Val B : Type) [DecidableEq B] : LaneInv where
  Config := GCfg Loc Val B
  World _ := (Loc → Val) × (Nat → B)
  spec c := specStep c.n c.f c.g
  model c := guardStep c.n c.f c.g
  impl c := guardStep c.n c.f c.g
  Init _ _ := True
  Inv _ _ _ := True
  init_inv _ _ _ := trivial
  keep _ _ _ _ := trivial
  step_ok c i w _ := guard_eq_spec c.n c.f c.g i w
  gen_ok _ _ _ _ := rfl

/-- $$\mathrm{run}(\mathrm{guard}_c, k, w) = \mathrm{run}(\mathrm{spec}_c, k, w)$$ from **any** buffer,
for any loop, including ones that break `indep`. -/
theorem guarded_prefetch_correct (c : GCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B)) :
    run (guardStep c.n c.f c.g) k w = run (specStep c.n c.f c.g) k w :=
  family_inv (guardedLane Loc Val B) c k w trivial

/-- Under `LoopLane`'s invariant at item `i`, the guard agrees: the guarded step is psync's
unguarded `modelStep`. -/
theorem guard_agrees (c : Cfg Loc Val B) (i : Nat) (w : (Loc → Val) × (Nat → B))
    (h : ∀ j, i ≤ j → j < c.n → w.2 j = c.f j w.1) :
    guardStep c.n c.f c.g i w = modelStep c.n c.g i w := by
  simp only [guardStep, modelStep]
  split
  · rename_i hi; rw [if_pos (h i (Nat.le_refl i) hi)]
  · rfl

/-- On the mutant of `lane_needs_indep`: after item 0 the guard disagrees at item 1 (it fires),
yet the guarded run equals the spec's, while the unguarded model's run does not. -/
theorem guard_fires_on_mutant :
    let w0 : (Nat → Nat) × (Nat → Nat) := ((fun _ => 0), fun _ => 0)
    let w1 := guardStep 2 mf mg 0 w0
    w1.2 1 ≠ mf 1 w1.1 ∧
      run (guardStep 2 mf mg) 2 w0 = run (specStep 2 mf mg) 2 w0 ∧
      (run (modelStep 2 mg) 2 w0).1 2 ≠ (run (specStep 2 mf mg) 2 w0).1 2 := by
  exact ⟨by simp [guardStep, mf, mg], guarded_prefetch_correct ⟨2, mf, mg⟩ 2 _, lane_needs_indep.2⟩

/-- The guard's exit at item `i`: the prefetched value disagrees with the prefix on the current state. -/
def fires (f : Nat → (Loc → Val) → B) (i : Nat) (w : (Loc → Val) × (Nat → B)) : Prop :=
  w.2 i ≠ f i w.1

/-- One step: if the guard does not fire, the guarded step is the unguarded `modelStep`. -/
theorem guard_silent_step (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (i : Nat) (w : (Loc → Val) × (Nat → B))
    (h : ¬ fires f i w) : guardStep n f g i w = modelStep n g i w := by
  simp only [fires, Classical.not_not] at h
  simp only [guardStep, modelStep, if_pos h]

/-- **Exits-style replay for loops.** Run psync's unguarded rewrite and record, at each item, whether
the guard would fire. If no recorded exit fires along the run, the unguarded run equals the loop as
written. No `indep`, no `Prefetched`: the recorded check alone certifies the speculation. -/
theorem guard_silent_model (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (k : Nat) (w : (Loc → Val) × (Nat → B))
    (h : ∀ i, i < k → ¬ fires f i (run (modelStep n g) i w)) :
    run (modelStep n g) k w = run (specStep n f g) k w := by
  have hg : run (modelStep n g) k w = run (guardStep n f g) k w := by
    induction k with
    | zero => rfl
    | succ k ih =>
      have ih' := ih (fun i hi => h i (Nat.lt_succ_of_lt hi))
      show modelStep n g k (run (modelStep n g) k w) = guardStep n f g k (run (guardStep n f g) k w)
      rw [← ih', guard_silent_step n f g k _ (h k (Nat.lt_succ_self k))]
  rw [hg]; exact guarded_prefetch_correct ⟨n, f, g⟩ k w

/-- The check is not vacuous: on `lane_needs_indep`'s mutant the recorded exit fires at item 1
of the unguarded run (so `guard_silent_model` does not apply, and indeed the runs differ). -/
theorem mutant_fires : fires mf 1 (run (modelStep 2 mg) 1 ((fun _ => 0), fun _ => 0)) := by
  simp [fires, run, modelStep, mf, mg]

omit [DecidableEq B] in
/-- Along the loop as written, `LoopLane`'s invariant holds at every item: `indep` keeps it. -/
theorem spec_inv (c : Cfg Loc Val B) (w : (Loc → Val) × (Nat → B)) (h : Prefetched c.n c.f w) :
    ∀ i, (lane Loc Val B).Inv c i (run (specStep c.n c.f c.g) i w)
  | 0 => (lane Loc Val B).init_inv c w h
  | i + 1 => (lane Loc Val B).keep c i _ (spec_inv c w h i)

omit [DecidableEq B] in
/-- **The static rule implies the dynamic check.** For a loop the macro accepts (`indep`), started
from a prefetched buffer, the recorded guard never fires at any item `i < n` along the unguarded
run. So `guard_silent_model`'s hypothesis is discharged by `indep` for `k ≤ n`: the guard is a
strictly weaker certificate than the macro's footprint rule, never a stronger one. -/
theorem indep_silent (c : Cfg Loc Val B) (w : (Loc → Val) × (Nat → B)) (h : Prefetched c.n c.f w)
    (i : Nat) (hi : i < c.n) : ¬ fires c.f i (run (modelStep c.n c.g) i w) := by
  rw [loop_prefetch_correct c i w h]
  intro hf; exact hf (spec_inv c w h i i (Nat.le_refl i) hi)

/-- The two certificates agree on accepted loops: `indep` discharges `guard_silent_model` for
every `k ≤ n`, giving `loop_prefetch_correct` back through the guard. -/
theorem indep_via_guard (c : Cfg Loc Val B) (w : (Loc → Val) × (Nat → B)) (h : Prefetched c.n c.f w)
    (k : Nat) (hk : k ≤ c.n) :
    run (modelStep c.n c.g) k w = run (specStep c.n c.f c.g) k w :=
  guard_silent_model c.n c.f c.g k w fun i hi => indep_silent c w h i (Nat.lt_of_lt_of_le hi hk)

end PsyncLoop

#print axioms PsyncLoop.guarded_prefetch_correct
#print axioms PsyncLoop.guard_agrees
#print axioms PsyncLoop.guard_fires_on_mutant
#print axioms PsyncLoop.guard_silent_model
#print axioms PsyncLoop.mutant_fires
#print axioms PsyncLoop.indep_silent
#print axioms PsyncLoop.indep_via_guard

/-! ## The guard as a literal `XOp.exit` over psync's operations

Over `OpCfg` (LoopLane), item `i`'s prefetch is valid at use iff re-running the prefix changes
nothing, `(p i).run s = s` (`Fresh`). Here that check is an Exits.lean exit: item `i` is the
`XOp` whose op is the rest `r i` with its read footprint widened by the prefix's reads and writes
(the locations the check inspects), and whose exit is `some i` iff the prefix is not fresh.
`exit_dep` holds because freshness depends only on those locations.

* `guardX_silent_correct`: if sequential execution with exits (`seqX`) records no exit over items
  `0..k-1`, its state is the loop as written, `run (opSpec c) k s`. No `Fresh`, and `hrp` unused.
* `fresh_silent`: from a prefetched state (`Fresh c 0`) no exit fires for `k ≤ n` (`hrp` keeps it).
-/

namespace PsyncLoop
open Psync

variable {Loc Val : Type}

/-- `o` with its read footprint widened by `R'`: same run, same writes. -/
def widenR (o : Op Loc Val) (R' : Loc → Prop) : Op Loc Val where
  run := o.run
  R l := o.R l ∨ R' l
  W := o.W
  frame := o.frame
  local_dep s s' h := o.local_dep s s' (fun l hr => h l (Or.inl hr))

/-- Freshness of `p` depends only on `p`'s reads and writes. -/
theorem fresh_dep (p : Op Loc Val) (s s' : State Loc Val) (h : ∀ l, p.R l ∨ p.W l → s l = s' l) :
    p.run s = s ↔ p.run s' = s' := by
  have key : ∀ l, (p.run s l = s l ↔ p.run s' l = s' l) := by
    intro l
    by_cases hw : p.W l
    · rw [p.local_dep s s' (fun l hr => h l (Or.inl hr)) l hw, h l (Or.inr hw)]
    · rw [p.frame s l hw, p.frame s' l hw]; simp
  constructor
  · intro e; funext l; exact (key l).1 (congrFun e l)
  · intro e; funext l; exact (key l).2 (congrFun e l)

open Classical in
/-- Item `i` as an Exits.lean statement: run the rest; exit `some i` iff the prefetch is stale. -/
noncomputable def guardX (c : OpCfg Loc Val) (i : Nat) : XOp Loc Val Nat where
  op := widenR (c.r i) (fun l => (c.p i).R l ∨ (c.p i).W l)
  exit s := if (c.p i).run s = s then none else some i
  exit_dep s s' h := by
    have e := fresh_dep (c.p i) s s' (fun l hl => h l (Or.inr hl))
    by_cases hs : (c.p i).run s = s
    · rw [if_pos hs, if_pos (e.1 hs)]
    · rw [if_neg hs, if_neg (fun h' => hs (e.2 h'))]

/-- Items `a, a+1, …, a+m-1` as guarded statements, in program order. -/
noncomputable def guardList (c : OpCfg Loc Val) : Nat → Nat → List (XOp Loc Val Nat)
  | _, 0 => []
  | a, m + 1 => guardX c a :: guardList c (a + 1) m

theorem guardX_exit_none (c : OpCfg Loc Val) (i : Nat) (s : State Loc Val) :
    (guardX c i).exit s = none ↔ (c.p i).run s = s := by
  simp only [guardX]; split <;> simp_all

theorem guardList_silent (c : OpCfg Loc Val) (s0 : State Loc Val) :
    ∀ m a, a + m ≤ c.n → (seqX (guardList c a m) (run (opSpec c) a s0)).2 = none →
      (seqX (guardList c a m) (run (opSpec c) a s0)).1 = run (opSpec c) (a + m) s0
  | 0, a, _, _ => rfl
  | m + 1, a, hk, h => by
    have ha : a < c.n := by omega
    simp only [guardList, seqX] at h ⊢
    cases he : (guardX c a).exit (run (opSpec c) a s0) with
    | some e => simp [he] at h
    | none =>
      simp only [he] at h ⊢
      have hf := (guardX_exit_none c a _).1 he
      have hstep : (guardX c a).op.run (run (opSpec c) a s0) = run (opSpec c) (a + 1) s0 := by
        show (c.r a).run _ = opSpec c a _
        simp only [opSpec, if_pos ha, hf]
      rw [hstep] at h ⊢
      rw [guardList_silent c s0 m (a + 1) (by omega) h]
      congr 1; omega

/-- $$k \le n \wedge \mathrm{seq}_X(\mathrm{guards}_{0..k}, s).\mathrm{exit} = \mathrm{none} \implies
\mathrm{seq}_X(\mathrm{guards}_{0..k}, s).\mathrm{state} = \mathrm{run}(\mathrm{iterations}, k, s)$$

**The guard as an exit.** Run the rests sequentially as Exits.lean statements; if no recorded
exit fires, the state is the loop as written. No `Fresh` assumption. -/
theorem guardX_silent_correct (c : OpCfg Loc Val) (k : Nat) (s : State Loc Val) (hk : k ≤ c.n)
    (h : (seqX (guardList c 0 k) s).2 = none) :
    (seqX (guardList c 0 k) s).1 = run (opSpec c) k s := by
  have := guardList_silent c s k 0 (by omega) h
  simpa using this

theorem guardList_fresh (c : OpCfg Loc Val) (s0 : State Loc Val) (h0 : Fresh c 0 s0) :
    ∀ m a, a + m ≤ c.n → (seqX (guardList c a m) (run (opSpec c) a s0)).2 = none
  | 0, _, _ => rfl
  | m + 1, a, hk => by
    have ha : a < c.n := by omega
    have inv : Fresh c a (run (opSpec c) a s0) := by
      clear hk ha
      induction a with
      | zero => exact h0
      | succ a ih => exact (opLane Loc Val).keep c a _ ih
    have hf : (c.p a).run (run (opSpec c) a s0) = run (opSpec c) a s0 := inv a (Nat.le_refl a) ha
    simp only [guardList, seqX, (guardX_exit_none c a _).2 hf]
    have hstep : (guardX c a).op.run (run (opSpec c) a s0) = run (opSpec c) (a + 1) s0 := by
      show (c.r a).run _ = opSpec c a _
      simp only [opSpec, if_pos ha, hf]
    rw [hstep]; exact guardList_fresh c s0 h0 m (a + 1) (by omega)

/-- **The macro's rule implies the exit never fires**: from a prefetched state, sequential
execution of the guarded items `0..k-1` (`k ≤ n`) records no exit. -/
theorem fresh_silent (c : OpCfg Loc Val) (k : Nat) (s : State Loc Val) (hk : k ≤ c.n)
    (h : Fresh c 0 s) : (seqX (guardList c 0 k) s).2 = none := by
  have := guardList_fresh c s h k 0 (by omega)
  simpa using this

/-- $$xs.\mathrm{fst} = \mathrm{guards}_{<k} \wedge [\![L]\!]s = [\![\mathrm{rec}(xs)]\!]s \wedge
\mathrm{firstExit}(\mathrm{slots}) = \mathrm{none} \implies
[\![L]\!]s|_{\neg\mathrm{Slot}} = \mathrm{run}(\mathrm{iterations}, k, s)|_{\neg\mathrm{Slot}}$$

**The prefetch guard as an Exits.lean exit, under reordering.** The guarded items, each recording
its exit in its own slot, run in any order `L` that ends as program order does. If the replayed
slots record no exit, the run is the loop as written off the slots: commit. No `Fresh`, no
`SpecSafe` (a fired guard is followed by rests that write, so `SpecSafe` fails; that case is
discarded and recovered by `LoopRecover.recover`). -/
theorem guard_exits_commit [DecidableEq Loc] (Slot : Loc → Prop) (c : OpCfg Loc Val) (k : Nat)
    (hk : k ≤ c.n) (enc : Option Nat → Val) (dec : Val → Option Nat) (hdec : ∀ o, dec (enc o) = o)
    (xs : List (XOp Loc Val Nat × Loc)) (hxs : xs.map Prod.fst = guardList c 0 k)
    (hslot : ∀ p ∈ xs, Slot p.2)
    (hclean : ∀ p ∈ xs, ∀ l, Slot l → ¬ p.1.op.R l ∧ ¬ p.1.op.W l)
    (hnd : (xs.map Prod.snd).Nodup) (L : List (Op Loc Val)) (s : State Loc Val)
    (hL : runAll L s = runAll (recProg enc xs) s)
    (hnone : firstExit (slotsOf dec (runAll L s) xs) = none) :
    ∀ l, ¬ Slot l → runAll L s l = run (opSpec c) k s l := by
  obtain ⟨h1, h2⟩ := exits_commit Slot enc dec hdec xs hslot hclean hnd L s hL hnone
  rw [hxs] at h1 h2
  intro l hl
  rw [h1 l hl, guardX_silent_correct c k s hk h2]

end PsyncLoop

#print axioms PsyncLoop.guardX_silent_correct
#print axioms PsyncLoop.fresh_silent
#print axioms PsyncLoop.guard_exits_commit

/-! ## End to end: prefetch in any order, then the guarded rests

`guardX_silent_correct` and `fresh_silent` start from a state that is already prefetched. Here the
prefix level is part of the statement: the prefixes complete in any order `m` (a permutation, as in
`prefetch_correct_perm`), then the rests run as guarded Exits.lean items. No exit fires, and the
state is the sequential loop's from `s0`. Discard and recovery after a fired exit: `LoopRecover.lean`.
-/

namespace PsyncLoop
open Psync

variable {Loc Val : Type}

/-- The rests-only lane run is the rests in item order. -/
theorem run_opModel (c : OpCfg Loc Val) :
    ∀ k, k ≤ c.n → ∀ s, run (opModel c) k s = runAll (upTo c.r k) s
  | 0, _, _ => rfl
  | k + 1, hk, s => by
    show opModel c k (run (opModel c) k s) = _
    rw [run_opModel c k (by omega) s, upTo, runAll_append]
    simp only [opModel, if_pos (show k < c.n by omega), runAll]

/-- $$m \sim p_{<n} \implies \mathrm{seq}_X(\mathrm{guards}_{<n}, [\![m]\!]s_0) =
([\![\mathrm{seqLoop}(n)]\!]s_0, \mathrm{none})$$

**Prefetch, then guard, end to end.** The prefixes complete in any order; the guarded rests then
record no exit, and the state equals the loop as written, run from `s0`. -/
theorem guard_prefetch_end_to_end (c : OpCfg Loc Val)
    (hpp : ∀ i j, i < j → j < c.n → Independent (c.p i) (c.p j))
    (hfresh : ∀ j, j < c.n → ∀ l, (c.p j).W l → ¬ (c.p j).R l)
    {m : List (Op Loc Val)} (hm : (upTo c.p c.n).Perm m) (s0 : State Loc Val) :
    (seqX (guardList c 0 c.n) (runAll m s0)).2 = none ∧
    (seqX (guardList c 0 c.n) (runAll m s0)).1 = runAll (seqLoop c.p c.r c.n) s0 := by
  have hi : InterleaveAll (chains c.p c.n) m := chains_eq_map c.p c.n ▸ interleaveAll_of_perm hm
  have hf := prefetched_init c hpp hfresh hi s0
  have hs := fresh_silent c c.n _ (Nat.le_refl _) hf
  refine ⟨hs, ?_⟩
  rw [guardX_silent_correct c c.n _ (Nat.le_refl _) hs, ← op_prefetch_correct c c.n _ hf,
    run_opModel c c.n (Nat.le_refl _), ← runAll_append,
    prefetch_correct_perm c.p c.r c.n hpp c.hrp hm s0]

/-- The LoopPerm witness loop as an `OpCfg`: copy input `i` to slot `i`, add slot `i` to `0`. -/
def wCfg (n : Nat) : OpCfg Nat Nat where
  n := n
  p := wPre
  r := wRest
  hrp := (witness_indep n).2

/-- The end-to-end theorem is not vacuous: its hypotheses hold for `wCfg n`, every `n`. -/
theorem wCfg_end_to_end (n : Nat) {m : List (Op Nat Nat)} (hm : (upTo wPre n).Perm m)
    (s0 : State Nat Nat) :
    (seqX (guardList (wCfg n) 0 n) (runAll m s0)).2 = none ∧
    (seqX (guardList (wCfg n) 0 n) (runAll m s0)).1 = runAll (seqLoop wPre wRest n) s0 :=
  guard_prefetch_end_to_end (wCfg n) (witness_indep n).1
    (fun j _ l hw hr => by simp only [wCfg, wPre] at hw hr; omega) hm s0

/-- A concrete `n = 2` run with state-changing prefixes, completed out of order (`p 1` first):
inputs 5 and 7 reach the accumulator, and the guarded rests record no exit. -/
theorem wCfg_two_example :
    let s0 : State Nat Nat := fun l => if l = 1 then 5 else if l = 4 then 7 else 0
    (seqX (guardList (wCfg 2) 0 2) (runAll [wPre 1, wPre 0] s0)).2 = none ∧
    (seqX (guardList (wCfg 2) 0 2) (runAll [wPre 1, wPre 0] s0)).1 0 = 12 ∧
    (wPre 0).run s0 ≠ s0 ∧ (wPre 1).run s0 ≠ s0 := by
  intro s0
  have hm : (upTo wPre 2).Perm [wPre 1, wPre 0] := by
    show List.Perm [wPre 0, wPre 1] _; exact List.Perm.swap (wPre 1) (wPre 0) []
  obtain ⟨h1, h2⟩ := wCfg_end_to_end 2 hm s0
  refine ⟨h1, ?_, ?_, ?_⟩
  · rw [h2]; rfl
  · intro e; have := congrFun e 2; simp [wPre, s0] at this
  · intro e; have := congrFun e 5; simp [wPre, s0] at this

end PsyncLoop

#print axioms PsyncLoop.guard_prefetch_end_to_end
#print axioms PsyncLoop.wCfg_two_example

namespace PsyncLoop
open Psync

/-- A write to item 1's input after prefetch makes its saved zero stale. This external
mutation is deliberately outside `wCfg`'s independent rests. -/
theorem input_write_fires :
    let prefetched := (wPre 1).run (fun _ => 0)
    let s := fun l => if l = 4 then 1 else prefetched l
    (guardX (wCfg 2) 1).exit s = some 1 ∧ (wPre 1).run s 5 = 1 ∧ s 5 = 0 := by
  intro prefetched s
  have stale : ((wCfg 2).p 1).run s ≠ s := by
    intro e
    have h := congrFun e 5
    simp [wCfg, wPre, s, prefetched] at h
  exact ⟨by simp only [guardX, if_neg stale], rfl, rfl⟩

/-- An unrelated write after the same prefetch leaves the literal exit silent. -/
theorem unrelated_write_silent :
    let prefetched := (wPre 1).run (fun _ => 0)
    let s := fun l => if l = 8 then 1 else prefetched l
    (guardX (wCfg 2) 1).exit s = none := by
  intro prefetched s
  apply (guardX_exit_none _ _ _).2
  funext l
  by_cases h : l = 5 <;> simp [wCfg, wPre, s, prefetched, h]

end PsyncLoop

#print axioms PsyncLoop.input_write_fires
#print axioms PsyncLoop.unrelated_write_silent

/-! ## `guard_exits_commit` is not vacuous

Its slot hypotheses and `hnone` hold together for `wCfg n`: slots are the unused places `3i+3`,
the state is prefetched in any order, and the replayed slots record no exit. -/

namespace PsyncLoop
open Psync

variable {Loc Val : Type}

theorem firstExit_outcomes_none {E : Type} :
    ∀ (xs : List (XOp Loc Val E)) (s : State Loc Val), (seqX xs s).2 = none →
      firstExit (outcomes xs s) = none
  | [], _, _ => rfl
  | x :: xs, s, h => by
    cases hx : x.exit s with
    | some e => simp [seqX, hx] at h
    | none =>
      simp only [seqX, hx] at h
      simp only [outcomes, hx, firstExit]
      exact firstExit_outcomes_none xs _ h

theorem guardList_eq_map (c : OpCfg Loc Val) :
    ∀ m a, guardList c a m = (List.range' a m).map (guardX c)
  | 0, _ => rfl
  | m + 1, a => by
    simp only [guardList, List.range'_succ, List.map_cons, guardList_eq_map c m (a + 1)]

/-- Places `wCfg` never touches. -/
def wSlot (l : Nat) : Prop := l % 3 = 0 ∧ l ≠ 0
def wEnc : Option Nat → Nat | none => 0 | some i => i + 1
def wDec : Nat → Option Nat | 0 => none | v + 1 => some v

/-- Item `i`'s guard, recording into slot `3i+3`. -/
noncomputable def wXs (n : Nat) : List (XOp Nat Nat Nat × Nat) :=
  (List.range n).map fun i => (guardX (wCfg n) i, 3 * i + 3)

/-- Every hypothesis of `guard_exits_commit` holds on `wCfg n` after an any-order prefetch, for
every run `L` ending as the recording program does (e.g. `L = recProg wEnc (wXs n)`): the slots
record no exit, and off the slots the run is the loop as written from `s0`. -/
theorem wCfg_exits_commit (n : Nat) {m : List (Op Nat Nat)} (hm : (upTo wPre n).Perm m)
    (s0 : State Nat Nat) (L : List (Op Nat Nat))
    (hL : runAll L (runAll m s0) = runAll (recProg wEnc (wXs n)) (runAll m s0)) :
    firstExit (slotsOf wDec (runAll L (runAll m s0)) (wXs n)) = none ∧
      ∀ l, ¬ wSlot l → runAll L (runAll m s0) l = runAll (seqLoop wPre wRest n) s0 l := by
  have hdec : ∀ o, wDec (wEnc o) = o := fun o => by cases o <;> rfl
  have hxs : (wXs n).map Prod.fst = guardList (wCfg n) 0 n := by
    rw [guardList_eq_map, ← List.range_eq_range']; simp only [wXs, List.map_map]; rfl
  have hslot : ∀ p ∈ wXs n, wSlot p.2 := by
    intro p hp; simp only [wXs, List.mem_map] at hp
    obtain ⟨i, -, rfl⟩ := hp; simp only [wSlot]; omega
  have hclean : ∀ p ∈ wXs n, ∀ l, wSlot l → ¬ p.1.op.R l ∧ ¬ p.1.op.W l := by
    intro p hp l hl; simp only [wXs, List.mem_map] at hp
    obtain ⟨i, -, rfl⟩ := hp
    simp only [guardX, widenR, wCfg, wPre, wRest, wSlot] at hl ⊢
    refine ⟨?_, ?_⟩ <;> omega
  have hnd : ((wXs n).map Prod.snd).Nodup := by
    simp only [wXs, List.map_map]
    refine List.Pairwise.map _ ?_ List.nodup_range
    intro a b hab h; apply hab; dsimp only [Function.comp] at h; omega
  have hm' : (upTo (wCfg n).p (wCfg n).n).Perm m := hm
  have hi : InterleaveAll (chains (wCfg n).p (wCfg n).n) m :=
    chains_eq_map (wCfg n).p (wCfg n).n ▸ interleaveAll_of_perm hm'
  have hf := prefetched_init (wCfg n) (witness_indep n).1
    (fun j _ l hw hr => by simp only [wCfg, wPre] at hw hr; omega) hi s0
  have hs := fresh_silent (wCfg n) n _ (Nat.le_refl _) hf
  have hnone : firstExit (slotsOf wDec (runAll L (runAll m s0)) (wXs n)) = none := by
    obtain ⟨-, h2⟩ := recProg_agree wSlot wEnc wDec hdec (wXs n) hslot hclean hnd
      (runAll m s0) (runAll m s0) (fun _ _ => rfl)
    rw [hL, h2, hxs]; exact firstExit_outcomes_none _ _ hs
  refine ⟨hnone, fun l hl => ?_⟩
  rw [guard_exits_commit wSlot (wCfg n) n (Nat.le_refl _) wEnc wDec hdec (wXs n) hxs hslot hclean
    hnd L _ hL hnone l hl, ← guardX_silent_correct (wCfg n) n _ (Nat.le_refl _) hs,
    (wCfg_end_to_end n hm s0).2]

end PsyncLoop

#print axioms PsyncLoop.wCfg_exits_commit
