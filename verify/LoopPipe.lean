import LoopLane
import LoopAdjacent

/-!
# The depth-one loop pipeline as a member of the family (#1534)

The BRIEF's schedule: iteration `i` issues `read (i+1)` on the current state, then runs
`body i` with the value read one iteration earlier. Its premise is the adjacent one,
`W i ∩ R (i+1) = ∅`, weaker than `Cfg.indep`, which psync's all-at-entry prefix level needs
(`adjacent_not_enough`, LoopAdjacent.lean).

* World: `(s, b)`, state and buffer, as in `LoopLane.lane`.
* `pipeStep`: run the rest with `b i`, and buffer `f (i+1) s` read *before* the rest.
* `pipeSpec`: the loop as written, plus the same ghost buffer write, so model and spec share a
  world. `pipeSpec_fst`: the ghost write never reaches the state.
* `Inv i`: `i < n → b i = f i s`. Only the next item's value must match; `keep` needs one
  `f_dep` and one `g_frame`, guarded by the adjacent premise. `keep` never uses `Inv i`: the
  spec writes the next buffer itself, so `Inv i` serves only `step_ok`.
* `gen_ok`: `rfl`, the same open P5 seam as `LoopLane` (no emitter produces this schedule).
* Scope limit: at `i = n - 1`, `pipeStep` still evaluates `f n`, a read past the loop, and
  buffers it in `b n`, which nothing uses. That is harmless here only because `f` is total and
  pure. A hardware emitter must guard the issue (`i + 1 < n`) or prove the extra read safe.

Checks: `pipe_adjacent_ok` (LoopAdjacent's items: sound at depth one, at the location where
all-at-entry is unsound) and `pipe_needs_adj` (LoopLane's `mf`/`mg`: the adjacent premise fails
and the runs differ).
-/

namespace PsyncLoop.Pipe
open PsyncLoop

/-- Buffer write. Local, so the file needs no `Function.update` (Mathlib). -/
def upd {B : Type} (b : Nat → B) (k : Nat) (v : B) : Nat → B := fun j => if j = k then v else b j

theorem upd_self {B : Type} (b : Nat → B) (k : Nat) (v : B) : upd b k v k = v := if_pos rfl

/-- A loop accepted for the depth-one pipeline: only adjacent items are checked. -/
structure PCfg (Loc Val B : Type) where
  n : Nat
  f : Nat → (Loc → Val) → B
  R : Nat → Loc → Prop
  f_dep : ∀ i s s', (∀ l, R i l → s l = s' l) → f i s = f i s'
  g : Nat → B → (Loc → Val) → (Loc → Val)
  W : Nat → Loc → Prop
  g_frame : ∀ i v s l, ¬ W i l → g i v s l = s l
  adj : ∀ i, i + 1 < n → ∀ l, W i l → ¬ R (i + 1) l

variable {Loc Val B : Type}

/-- Depth one: read the next item's prefix, then run the rest with the buffered value. -/
def pipeStep (n : Nat) (f : Nat → (Loc → Val) → B) (g : Nat → B → (Loc → Val) → (Loc → Val))
    (i : Nat) (w : (Loc → Val) × (Nat → B)) : (Loc → Val) × (Nat → B) :=
  if i < n then (g i (w.2 i) w.1, upd w.2 (i + 1) (f (i + 1) w.1)) else w

/-- The loop as written, with the same ghost buffer write. -/
def pipeSpec (n : Nat) (f : Nat → (Loc → Val) → B) (g : Nat → B → (Loc → Val) → (Loc → Val))
    (i : Nat) (w : (Loc → Val) × (Nat → B)) : (Loc → Val) × (Nat → B) :=
  if i < n then (g i (f i w.1) w.1, upd w.2 (i + 1) (f (i + 1) w.1)) else w

/-- The depth-one lane. -/
def pipeLane (Loc Val B : Type) : LaneInv where
  Config := PCfg Loc Val B
  World _ := (Loc → Val) × (Nat → B)
  spec c := pipeSpec c.n c.f c.g
  model c := pipeStep c.n c.f c.g
  impl c := pipeStep c.n c.f c.g
  Init c w := 0 < c.n → w.2 0 = c.f 0 w.1
  Inv c i w := i < c.n → w.2 i = c.f i w.1
  init_inv _ _ h := h
  keep c i w _ hi := by
    show (pipeSpec c.n c.f c.g i w).2 (i + 1) = c.f (i + 1) (pipeSpec c.n c.f c.g i w).1
    unfold pipeSpec
    rw [if_pos (by omega : i < c.n)]
    show upd w.2 (i + 1) (c.f (i + 1) w.1) (i + 1) = c.f (i + 1) (c.g i (c.f i w.1) w.1)
    rw [upd_self]
    exact c.f_dep (i + 1) _ _ fun l hr =>
      (c.g_frame i _ w.1 l fun hw => c.adj i hi l hw hr).symm
  step_ok c i w h := by
    simp only [pipeSpec, pipeStep]
    split
    · rename_i hi; rw [h hi]
    · rfl
  gen_ok _ _ _ _ := rfl

/-- The ghost buffer never reaches the state: the spec's state is the plain loop's, from any
buffer. -/
theorem pipeSpec_fst (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (b : Nat → B) (k : Nat)
    (w : (Loc → Val) × (Nat → B)) :
    (run (pipeSpec n f g) k w).1 = (run (specStep n f g) k (w.1, b)).1 := by
  induction k with
  | zero => rfl
  | succ k ih =>
    show (pipeSpec n f g k (run (pipeSpec n f g) k w)).1 =
      (specStep n f g k (run (specStep n f g) k (w.1, b))).1
    generalize run (pipeSpec n f g) k w = x at ih ⊢
    generalize run (specStep n f g) k (w.1, b) = y at ih ⊢
    unfold pipeSpec specStep
    split
    · dsimp only; rw [ih]
    · exact ih

/-- $$b_0 = f_0(s) \implies \mathrm{run}(\mathrm{pipe}_c, k, (s, b)).1 = \mathrm{run}(\mathrm{loop}_c, k, (s, b')).1$$

**Depth one.** From the read before the loop, the pipelined loop's state is the loop's state,
for every loop whose adjacent items are independent and every number of steps. -/
theorem pipe_correct (c : PCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B))
    (b : Nat → B) (h : 0 < c.n → w.2 0 = c.f 0 w.1) :
    (run (pipeStep c.n c.f c.g) k w).1 = (run (specStep c.n c.f c.g) k (w.1, b)).1 := by
  have e : run (pipeStep c.n c.f c.g) k w = run (pipeSpec c.n c.f c.g) k w :=
    family_inv (pipeLane Loc Val B) c k w h
  rw [e]
  exact pipeSpec_fst c.n c.f c.g b k w

/-! ## Checks -/

open PsyncLoop.Adjacent in
/-- LoopAdjacent's items are a depth-one loop: the adjacent premise is all `PCfg` asks. -/
def adjCfg : PCfg Nat Nat Nat where
  n := 3
  f := af
  R := aR
  f_dep := af_dep
  g := ag
  W := aW
  g_frame := ag_frame
  adj := by rintro i _ l (⟨_, _⟩ | _) ⟨_, _⟩ <;> omega

open PsyncLoop.Adjacent in
/-- The schedule boundary on one input: at location 3, where the all-at-entry run differs from
the loop (`adjacent_not_enough`), the depth-one run equals it. -/
theorem pipe_adjacent_ok :
    (run (pipeStep 3 af ag) 3 ((fun _ => 0), fun _ => 0)).1 3 =
      (run (specStep 3 af ag) 3 ((fun _ => 0), fun _ => 0)).1 3 := by
  simp [run, pipeStep, specStep, af, ag, upd]

/-- The mutant: item 0's rest writes the total that item 1's prefix reads, so the adjacent
premise fails, and the depth-one run differs from the loop at location 2. -/
theorem pipe_needs_adj :
    (run (pipeStep 2 mf mg) 2 ((fun _ => 0), fun _ => 0)).1 2 ≠
      (run (specStep 2 mf mg) 2 ((fun _ => 0), fun _ => 0)).1 2 := by
  simp [run, pipeStep, specStep, mf, mg, upd]

/-! ## The BRIEF's form: folds over the iterations (#1866) -/

/-- `run` is the left fold of the steps over the iterations `0, …, k-1`. -/
theorem run_foldl {W : Type} (step : Nat → W → W) (k : Nat) (w : W) :
    run step k w = (List.range k).foldl (fun w i => step i w) w := by
  induction k with
  | zero => rfl
  | succ k ih => rw [List.range_succ, List.foldl_append, ← ih]; rfl

/-- $$b_0 = f_0(s) \implies \mathrm{foldl}\,\mathrm{pipe}_c\,(s, b)\,[0, n) = \mathrm{foldl}\,\mathrm{loop}_c\,(s, b')\,[0, n)$$

`pipe_correct` as the BRIEF states it: the two folds over the loop's `n` iterations end in the
same state. -/
theorem pipe_fold (c : PCfg Loc Val B) (w : (Loc → Val) × (Nat → B)) (b : Nat → B)
    (h : 0 < c.n → w.2 0 = c.f 0 w.1) :
    ((List.range c.n).foldl (fun w i => pipeStep c.n c.f c.g i w) w).1 =
      ((List.range c.n).foldl (fun w i => specStep c.n c.f c.g i w) (w.1, b)).1 := by
  rw [← run_foldl, ← run_foldl]
  exact pipe_correct c c.n w b h

/-- **The mutant has no footprint.** No read sets `R` and write sets `W` make `mf`/`mg` a
`PCfg`: `pipe_correct` would then contradict `pipe_needs_adj`. So the mutant fails the adjacent
premise for every footprint that meets `f_dep` and `g_frame`, not only for the one in prose. -/
theorem mutant_no_pcfg : ¬ ∃ c : PCfg Nat Nat Nat, c.n = 2 ∧ c.f = mf ∧ c.g = mg := by
  rintro ⟨⟨n, f, R, f_dep, g, W, g_frame, adj⟩, rfl, rfl, rfl⟩
  exact pipe_needs_adj
    (congrFun (pipe_correct ⟨2, mf, R, f_dep, mg, W, g_frame, adj⟩ 2 _ _ fun _ => rfl) 2)

end PsyncLoop.Pipe

#print axioms PsyncLoop.Pipe.pipe_correct
#print axioms PsyncLoop.Pipe.pipe_fold
#print axioms PsyncLoop.Pipe.mutant_no_pcfg
#print axioms PsyncLoop.Pipe.pipe_adjacent_ok
#print axioms PsyncLoop.Pipe.pipe_needs_adj
