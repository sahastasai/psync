import Family
import Loops

/-!
# psync's loop prefetch as a member of the family (P3, `LaneInv`)

The steps are the loop's iterations. Item `i`'s prefix computes a value `f i s` from what it
reads (`R i`), and its rest `g i v` uses that value and writes only `W i`.

* The world is the program's state together with the prefetch buffer: `(s, b)`.
* `spec`, the loop as written: iteration `i` computes `f i s` now and runs the rest with it.
* `model`, psync's rewrite: iteration `i` runs the rest with the prefetched `b i`.
* `Init`: the prefix level has run, so `b j = f j s` for every item. That this level, run in any
  interleaving under the bound, computes exactly this is `prefetch_correct` and `level_correct`
  (Loops.lean, Schedule.lean).
* `Inv c i`: **the prefetched value equals the state's value at use**, for every item not yet
  used: `∀ j, i ≤ j < n → b j = f j s`.
* `keep`: no rest writes what a later prefix reads (`indep`), so a spec step keeps `Inv`.
* `step_ok`: under `Inv`, the model's step is the spec's.
* `gen_ok`: **OPEN.** That the emitted Rust runs `model` is P5 for loops, which psync-cert does
  not yet check. Here `impl := model`, so `gen_ok` is `rfl`: the model *taken as* the run.

Two instances: `lane` (values and a prefetch buffer) and `opLane`, over psync's own `Op`s, whose
`Init` is proved from the prefix level (`prefetched_init`).

`loop_prefetch_correct` and `op_prefetch_correct` are `family_inv` for these lanes. `lane_needs_indep` is the mutant: a rest
that writes what the next prefix reads makes the model's run differ from the spec's.
-/

namespace PsyncLoop

/-- A loop psync accepts, with values in `B` and state `Loc → Val`. -/
structure Cfg (Loc Val B : Type) where
  n : Nat
  f : Nat → (Loc → Val) → B
  R : Nat → Loc → Prop
  f_dep : ∀ i s s', (∀ l, R i l → s l = s' l) → f i s = f i s'
  g : Nat → B → (Loc → Val) → (Loc → Val)
  W : Nat → Loc → Prop
  g_frame : ∀ i v s l, ¬ W i l → g i v s l = s l
  /-- The rule the macro checks: no rest writes what a later prefix reads. -/
  indep : ∀ i j, i < j → j < n → ∀ l, W i l → ¬ R j l

variable {Loc Val B : Type}

/-- The loop as written: compute the prefix now, then run the rest. -/
def specStep (n : Nat) (f : Nat → (Loc → Val) → B) (g : Nat → B → (Loc → Val) → (Loc → Val))
    (i : Nat) (w : (Loc → Val) × (Nat → B)) : (Loc → Val) × (Nat → B) :=
  if i < n then (g i (f i w.1) w.1, w.2) else w

/-- psync's rewrite: run the rest with the prefetched value. -/
def modelStep (n : Nat) (g : Nat → B → (Loc → Val) → (Loc → Val))
    (i : Nat) (w : (Loc → Val) × (Nat → B)) : (Loc → Val) × (Nat → B) :=
  if i < n then (g i (w.2 i) w.1, w.2) else w

/-- The prefix level has run: every buffered value is the prefix's value at the start. -/
def Prefetched (n : Nat) (f : Nat → (Loc → Val) → B) (w : (Loc → Val) × (Nat → B)) : Prop :=
  ∀ j, j < n → w.2 j = f j w.1

/-- The loop lane. -/
def lane (Loc Val B : Type) : LaneInv where
  Config := Cfg Loc Val B
  World _ := (Loc → Val) × (Nat → B)
  spec c := specStep c.n c.f c.g
  model c := modelStep c.n c.g
  impl c := modelStep c.n c.g
  Init c := Prefetched c.n c.f
  Inv c i w := ∀ j, i ≤ j → j < c.n → w.2 j = c.f j w.1
  init_inv _ _ h j _ hj := h j hj
  keep c i w h j hij hj := by
    simp only [specStep]
    split
    · show w.2 j = c.f j (c.g i (c.f i w.1) w.1)
      rw [h j (Nat.le_of_succ_le hij) hj]
      exact c.f_dep j _ _ fun l hr =>
        (c.g_frame i _ w.1 l fun hw => c.indep i j hij hj l hw hr).symm
    · exact h j (Nat.le_of_succ_le hij) hj
  step_ok c i w h := by
    simp only [specStep, modelStep]
    split
    · rename_i hi; rw [h i (Nat.le_refl i) hi]
    · rfl
  gen_ok _ _ _ _ := rfl

/-- $$\mathrm{Prefetched}(w) \implies \mathrm{run}(\mathrm{model}_c, k, w) = \mathrm{run}(\mathrm{spec}_c, k, w)$$

**The family theorem for loops.** From any state whose prefix level has run, psync's prefetched
loop has the run of the loop as written, for every accepted loop, every item count and every
number of steps. -/
theorem loop_prefetch_correct (c : Cfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B))
    (h : Prefetched c.n c.f w) :
    run (modelStep c.n c.g) k w = run (specStep c.n c.f c.g) k w :=
  family_inv (lane Loc Val B) c k w h

/-! ## The mutant

Two items. The rest adds one to the total (location 0) and stores its prefetched value at
location `i + 1`; the prefix reads the total. Item 0's rest writes what item 1's prefix reads,
so `indep` fails, and the model's run differs from the spec's. -/

/-- Prefix: read the total. -/
def mf : Nat → (Nat → Nat) → Nat := fun _ s => s 0

/-- Rest: store the value at `i + 1`, add one to the total. -/
def mg : Nat → Nat → (Nat → Nat) → (Nat → Nat) := fun i v s l =>
  if l = 0 then s 0 + 1 else if l = i + 1 then v else s l

/-- $$\mathrm{Prefetched}(w_0) \wedge \mathrm{run}(\mathrm{model}, 2, w_0) \ne \mathrm{run}(\mathrm{spec}, 2, w_0)$$ -/
theorem lane_needs_indep :
    Prefetched 2 mf ((fun _ => 0), fun _ => 0) ∧
      (run (modelStep 2 mg) 2 ((fun _ => 0), fun _ => 0)).1 2 ≠
        (run (specStep 2 mf mg) 2 ((fun _ => 0), fun _ => 0)).1 2 := by
  refine ⟨fun j _ => rfl, ?_⟩
  simp [run, modelStep, specStep, mf, mg]

end PsyncLoop

#print axioms PsyncLoop.loop_prefetch_correct
#print axioms PsyncLoop.lane_needs_indep

/-! ## The same lane over psync's own operations

Here the world is psync's `State` (Schedule.lean), and a prefix is an `Op` that writes its outputs.
"The prefetched value equals the state's value at use" becomes: **running prefix `j` again
changes nothing**, `(p j).run s = s`. Then the lane's `Init` is not assumed: `prefetched_init`
proves that the prefix level establishes it, for any interleaving the bounded join takes, if no
prefix reads what it writes (its outputs are fresh). -/

namespace PsyncLoop
open Psync

/-- A loop psync accepts, over its own operations. -/
structure OpCfg (Loc Val : Type) where
  n : Nat
  p : Nat → Op Loc Val
  r : Nat → Op Loc Val
  /-- The macro's rule: no rest is in conflict with a later prefix. -/
  hrp : ∀ i j, i < j → j < n → Independent (r i) (p j)

variable {Loc Val : Type}

/-- Iteration `i` as written: the prefix, then the rest. -/
def opSpec (c : OpCfg Loc Val) (i : Nat) (s : State Loc Val) : State Loc Val :=
  if i < c.n then (c.r i).run ((c.p i).run s) else s

/-- Iteration `i` after prefetching: the rest only. -/
def opModel (c : OpCfg Loc Val) (i : Nat) (s : State Loc Val) : State Loc Val :=
  if i < c.n then (c.r i).run s else s

/-- The prefetch of every item not yet used is in the state. -/
def Fresh (c : OpCfg Loc Val) (i : Nat) (s : State Loc Val) : Prop :=
  ∀ j, i ≤ j → j < c.n → (c.p j).run s = s

/-- The loop lane over psync's operations. -/
def opLane (Loc Val : Type) : LaneInv where
  Config := OpCfg Loc Val
  World _ := State Loc Val
  spec := opSpec
  model := opModel
  impl := opModel
  Init c := Fresh c 0
  Inv := Fresh
  init_inv _ _ h := h
  keep c i s h j hij hj := by
    simp only [opSpec]
    split
    · rename_i hi
      rw [h i (Nat.le_refl i) hi]
      show (c.p j).run ((c.r i).run s) = (c.r i).run s
      rw [commute (c.r i) (c.p j) (c.hrp i j hij hj), h j (Nat.le_of_succ_le hij) hj]
    · exact h j (Nat.le_of_succ_le hij) hj
  step_ok c i s h := by
    simp only [opSpec, opModel]
    split
    · rename_i hi; rw [h i (Nat.le_refl i) hi]
    · rfl
  gen_ok _ _ _ _ := rfl

/-- $$\mathrm{Fresh}_0(s) \implies \mathrm{run}(\mathrm{rests}, k, s) = \mathrm{run}(\mathrm{iterations}, k, s)$$ -/
theorem op_prefetch_correct (c : OpCfg Loc Val) (k : Nat) (s : State Loc Val)
    (h : Fresh c 0 s) : run (opModel c) k s = run (opSpec c) k s :=
  family_inv (opLane Loc Val) c k s h

/-- An operation that does not read what it writes is idempotent. -/
theorem op_idem (o : Op Loc Val) (h : ∀ l, o.W l → ¬ o.R l) (s : State Loc Val) :
    o.run (o.run s) = o.run s := by
  funext l
  by_cases hw : o.W l
  · exact o.local_dep _ _ (fun l' hr => o.frame s l' (fun hw' => h l' hw' hr)) l hw
  · exact o.frame _ l hw

/-- $$m \in \textstyle\Vert_{j<n}[p_j] \implies \mathrm{Fresh}_0\bigl([\![ m ]\!](s_0)\bigr)$$

**`Init` is established by the prefix level**, in any interleaving, if the prefixes are pairwise
independent and none reads what it writes. -/
theorem prefetched_init (c : OpCfg Loc Val)
    (hpp : ∀ i j, i < j → j < c.n → Independent (c.p i) (c.p j))
    (hfresh : ∀ j, j < c.n → ∀ l, (c.p j).W l → ¬ (c.p j).R l)
    {m : List (Op Loc Val)} (hm : InterleaveAll (chains c.p c.n) m) (s0 : State Loc Val) :
    Fresh c 0 (runAll m s0) := by
  have hpw : PairwiseIndependent (chains c.p c.n) := by
    clear hm
    have : ∀ k, k ≤ c.n → PairwiseIndependent (chains c.p k) := by
      intro k hk
      induction k with
      | zero => trivial
      | succ k ih =>
        refine pairwise_snoc (ih (Nat.le_of_succ_le hk)) ?_
        intro c' hc' x hx y hy
        obtain ⟨i, hi, rfl⟩ := mem_chains hc'
        rw [List.mem_singleton.mp hx, List.mem_singleton.mp hy]
        exact hpp i k hi hk
    exact this c.n (Nat.le_refl _)
  rw [level_correct hpw hm, flatten_chains]
  -- by induction on the number of prefixes run
  have key : ∀ k, k ≤ c.n → ∀ j, j < k → (c.p j).run (runAll (upTo c.p k) s0) =
      runAll (upTo c.p k) s0 := by
    intro k hk
    induction k with
    | zero => intro j hj; exact absurd hj (Nat.not_lt_zero j)
    | succ k ih =>
      intro j hj
      simp only [upTo, runAll_append]
      show (c.p j).run ((c.p k).run (runAll (upTo c.p k) s0)) =
        (c.p k).run (runAll (upTo c.p k) s0)
      rcases Nat.lt_succ_iff_lt_or_eq.mp hj with hj | rfl
      · rw [← commute (c.p j) (c.p k) (hpp j k hj hk), ih (Nat.le_of_succ_le hk) j hj]
      · exact op_idem _ (hfresh j hk) _
  intro j _ hj
  exact key c.n (Nat.le_refl _) j hj

end PsyncLoop

#print axioms PsyncLoop.op_prefetch_correct
#print axioms PsyncLoop.prefetched_init
