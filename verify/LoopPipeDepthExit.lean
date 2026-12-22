import LoopPipeDepth
import LoopPipeExit

/-!
# The depth-d pipeline guard is an exit (#1571)

`LoopPipeDepth` (#1569) needs the static window premise `win`: no body writes what a read already
in flight depends on. This file drops `win`, as `LoopPipeGuard`/`LoopPipeExit` do at depth one.

* `GDCfg`: no read or write sets. The guard's one obligation, `clash_sound`: if `clash i v s` is
  `false`, `body i` leaves every read in its window, `i < j ≤ i + d`, unchanged.
* `gdStep`: on a clash the whole window is replayed (re-read on the new state, `refill`).
  `gd_correct`: its state is the loop's, for every sound guard. No `win`.
* `ofDCfg`, `ofDCfg_step`: `win` is the guard that is constantly `false`; the guarded step is then
  exactly `depthStep`.
* `dSilentU`, `udepth_checked_correct`: evaluated on the unguarded run itself, a guard that never
  fires makes that run the loop's.
* `dpipeX`, `depth_exits_commit`: iteration `i` is an Exits `XOp` whose exit is `clash i`; on a
  silent replay Exits' sequential execution is the unguarded depth-`d` run, with no exit, and
  its state is the loop's.
* Mutant: `depth_needs_win`'s loop (`af`/`ag`, `d = 2`) with the tight guard "item 0 clashes".
  `tight` proves it sound, `tight_exits` shows the replay records the exit at item 0, which is
  where the unguarded run goes stale (`depth_needs_win`).

Scope: a model, as `LoopPipeGuard`; a hardware comparator meeting `clash_sound` is assumed, and
`gen_ok` is `rfl` (P5 open).
-/

namespace PsyncLoop.DepthExit
open PsyncLoop PsyncLoop.Pipe PsyncLoop.Depth Psync

/-- A loop with a run-time guard on its depth-`d` prefetch window. -/
structure GDCfg (Loc Val B : Type) where
  d : Nat
  hd : 0 < d
  n : Nat
  f : Nat → (Loc → Val) → B
  g : Nat → B → (Loc → Val) → (Loc → Val)
  clash : Nat → B → (Loc → Val) → Bool
  clash_sound : ∀ i v s, clash i v s = false →
    ∀ j, i < j → j ≤ i + d → j < n → f j (g i v s) = f j s

variable {Loc Val B : Type}

/-- Replay: every slot of item `i`'s window is read again on `s`. -/
def refill (c : GDCfg Loc Val B) (i : Nat) (s : Loc → Val) (b : Nat → B) : Nat → B :=
  fun j => if i < j ∧ j ≤ i + c.d then c.f j s else b j

/-- The guarded depth-`d` step: keep the window and issue `read (i+d)`, unless the guard fires. -/
def gdStep (c : GDCfg Loc Val B) (i : Nat) (w : (Loc → Val) × (Nat → B)) :
    (Loc → Val) × (Nat → B) :=
  if i < c.n then
    (c.g i (w.2 i) w.1, if c.clash i (w.2 i) w.1 then refill c i (c.g i (w.2 i) w.1) w.2
      else upd w.2 (i + c.d) (c.f (i + c.d) w.1))
  else w

/-- The loop as written, with the same ghost buffer writes. -/
def gdSpec (c : GDCfg Loc Val B) (i : Nat) (w : (Loc → Val) × (Nat → B)) :
    (Loc → Val) × (Nat → B) :=
  if i < c.n then
    (c.g i (c.f i w.1) w.1, if c.clash i (c.f i w.1) w.1 then refill c i (c.g i (c.f i w.1) w.1) w.2
      else upd w.2 (i + c.d) (c.f (i + c.d) w.1))
  else w

def gdLane (Loc Val B : Type) : LaneInv where
  Config := GDCfg Loc Val B
  World _ := (Loc → Val) × (Nat → B)
  spec := gdSpec
  model := gdStep
  impl := gdStep
  Init c w := ∀ j, j < c.d → j < c.n → w.2 j = c.f j w.1
  Inv c i w := ∀ j, i ≤ j → j < i + c.d → j < c.n → w.2 j = c.f j w.1
  init_inv _ _ h j _ hj := h j (by omega)
  keep c i w h j h1 h2 hn := by
    have hi : i < c.n := by omega
    show (gdSpec c i w).2 j = c.f j (gdSpec c i w).1
    unfold gdSpec
    rw [if_pos hi]
    dsimp only
    cases hc : c.clash i (c.f i w.1) w.1
    · simp only [Bool.false_eq_true, ↓reduceIte]
      rw [c.clash_sound i _ _ hc j (by omega) (by omega) hn]
      unfold upd
      split
      · rename_i e; subst e; rfl
      · exact h j (by omega) (by omega) hn
    · simp only [↓reduceIte, refill]
      rw [if_pos ⟨by omega, by omega⟩]
  step_ok c i w h := by
    simp only [gdSpec, gdStep]
    split
    · rename_i hi; rw [h i (Nat.le_refl i) (by have := c.hd; omega) hi]
    · rfl
  gen_ok _ _ _ _ := rfl

/-- The ghost buffer never reaches the state. -/
theorem gdSpec_fst (c : GDCfg Loc Val B) (b : Nat → B) (k : Nat) (w : (Loc → Val) × (Nat → B)) :
    (run (gdSpec c) k w).1 = (run (specStep c.n c.f c.g) k (w.1, b)).1 := by
  induction k with
  | zero => rfl
  | succ k ih =>
    show (gdSpec c k (run (gdSpec c) k w)).1 =
      (specStep c.n c.f c.g k (run (specStep c.n c.f c.g) k (w.1, b))).1
    generalize run (gdSpec c) k w = x at ih ⊢
    generalize run (specStep c.n c.f c.g) k (w.1, b) = y at ih ⊢
    unfold gdSpec specStep
    split
    · dsimp only; rw [ih]
    · exact ih

/-- **Guarded depth d.** From a prologue that reads the first `d` items, the guarded pipeline's
state is the loop's, for every sound guard. No window premise. -/
theorem gd_correct (c : GDCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B))
    (b : Nat → B) (h : ∀ j, j < c.d → j < c.n → w.2 j = c.f j w.1) :
    (run (gdStep c) k w).1 = (run (specStep c.n c.f c.g) k (w.1, b)).1 := by
  rw [show run (gdStep c) k w = run (gdSpec c) k w from family_inv (gdLane Loc Val B) c k w h]
  exact gdSpec_fst c b k w

/-- `win` is the guard that never fires. -/
def ofDCfg (c : DCfg Loc Val B) : GDCfg Loc Val B where
  d := c.d
  hd := c.hd
  n := c.n
  f := c.f
  g := c.g
  clash _ _ _ := false
  clash_sound i v s _ j h1 h2 hj := slot_frame c i j v s h1 h2 hj

theorem ofDCfg_step (c : DCfg Loc Val B) : gdStep (ofDCfg c) = depthStep c.d c.n c.f c.g := by
  funext i w; simp [gdStep, depthStep, ofDCfg]

/-! ## The guard checked on the unguarded run -/

/-- The unguarded depth-`d` prefetch of a guarded loop. -/
abbrev dU (c : GDCfg Loc Val B) := depthStep c.d c.n c.f c.g

/-- The guard never fires on the first `k` steps of the guarded run. -/
def dSilent (c : GDCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B)) : Prop :=
  ∀ i, i < k → c.clash i ((run (gdStep c) i w).2 i) (run (gdStep c) i w).1 = false

/-- The guard never fires on the first `k` steps of the unguarded run. -/
def dSilentU (c : GDCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B)) : Prop :=
  ∀ i, i < k → c.clash i ((run (dU c) i w).2 i) (run (dU c) i w).1 = false

theorem dU_silent (c : GDCfg Loc Val B) (w : (Loc → Val) × (Nat → B)) :
    ∀ k, dSilent c k w → run (dU c) k w = run (gdStep c) k w
  | 0, _ => rfl
  | k + 1, h => by
    show dU c k (run (dU c) k w) = gdStep c k (run (gdStep c) k w)
    rw [dU_silent c w k fun i hi => h i (by omega)]
    simp only [dU, depthStep, gdStep, h k (by omega)]
    rfl

theorem dSilentU_silent (c : GDCfg Loc Val B) (w : (Loc → Val) × (Nat → B)) :
    ∀ k, dSilentU c k w → dSilent c k w
  | 0, _ => fun i hi => absurd hi (Nat.not_lt_zero i)
  | k + 1, h => by
    have ih := dSilentU_silent c w k fun i hi => h i (by omega)
    intro i hi
    by_cases hik : i < k
    · exact ih i hik
    · obtain rfl : i = k := by omega
      rw [← dU_silent c w i ih]
      exact h i hi

/-- **Self-checked depth-d speculation.** If the guard, evaluated on the unguarded run, never
fires, that run equals the loop. -/
theorem udepth_checked_correct (c : GDCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B))
    (b : Nat → B) (h0 : ∀ j, j < c.d → j < c.n → w.2 j = c.f j w.1) (hs : dSilentU c k w) :
    (run (dU c) k w).1 = (run (specStep c.n c.f c.g) k (w.1, b)).1 := by
  rw [dU_silent c w k (dSilentU_silent c w k hs)]; exact gd_correct c k w b h0

/-! ## The guard as an Exits exit -/

/-- Iteration `i` of the unguarded depth-`d` pipeline, its guard as the exit. -/
def diterX (c : GDCfg Loc Val B) (i : Nat) : XOp Unit (PipeExit.PW Loc Val B) Nat where
  op := { run := fun s _ => dU c i (s ())
          R := fun _ => True
          W := fun _ => True
          frame := fun _ _ h => absurd trivial h
          local_dep := fun s s' h _ _ => by simp only [h () trivial] }
  exit s := if c.clash i ((s ()).2 i) (s ()).1 then some i else none
  exit_dep s s' h := by simp only [h () trivial]

/-- The first `k` iterations, in program order. -/
def dpipeX (c : GDCfg Loc Val B) : Nat → List (XOp Unit (PipeExit.PW Loc Val B) Nat)
  | 0 => []
  | k + 1 => dpipeX c k ++ [diterX c k]

theorem dpipeX_runAll (c : GDCfg Loc Val B) (w : PipeExit.PW Loc Val B) :
    ∀ k, runAll ((dpipeX c k).map XOp.op) (fun _ => w) () = run (dU c) k w
  | 0 => rfl
  | k + 1 => by
    simp only [dpipeX, List.map_append, runAll_append, List.map_cons, List.map_nil, runAll]
    exact congrArg (dU c k) (dpipeX_runAll c w k)

/-- A silent replay of the iterations' exits is `dSilentU`. -/
theorem dpipeX_silentU (c : GDCfg Loc Val B) (w : PipeExit.PW Loc Val B) :
    ∀ k, firstExit (outcomes (dpipeX c k) (fun _ => w)) = none → dSilentU c k w
  | 0, _ => fun i hi => absurd hi (Nat.not_lt_zero i)
  | k + 1, h => by
    rw [dpipeX, outcomes_append] at h
    obtain ⟨h1, h2⟩ := PipeExit.firstExit_append_none _ _ h
    intro i hi
    by_cases hik : i < k
    · exact dpipeX_silentU c w k h1 i hik
    · obtain rfl : i = k := by omega
      simp only [outcomes, diterX, dpipeX_runAll] at h2
      cases hc : c.clash i ((run (dU c) i w).2 i) (run (dU c) i w).1 with
      | false => rfl
      | true => simp [hc, firstExit] at h2

/-- **The depth-d guard as exit.** If the replayed exits of the first `k` iterations are silent,
sequential execution with exits is the unguarded depth-`d` run with no exit, and that run's state
is the loop's. No window premise. -/
theorem depth_exits_commit (c : GDCfg Loc Val B) (k : Nat) (w : PipeExit.PW Loc Val B)
    (b : Nat → B) (h0 : ∀ j, j < c.d → j < c.n → w.2 j = c.f j w.1)
    (hnone : firstExit (outcomes (dpipeX c k) (fun _ => w)) = none) :
    (seqX (dpipeX c k) (fun _ => w)).2 = none ∧
      ((seqX (dpipeX c k) (fun _ => w)).1 ()).1 = (run (specStep c.n c.f c.g) k (w.1, b)).1 := by
  rw [seqX_of_firstExit_none _ _ hnone]
  exact ⟨rfl, (congrArg Prod.fst (dpipeX_runAll c w k)).trans
    (udepth_checked_correct c k w b h0 (dpipeX_silentU c w k hnone))⟩

/-! ## Mutant -/

open PsyncLoop.Adjacent in
/-- `depth_needs_win`'s loop at depth two, with the tight guard: only item 0 (which writes the
location item 2 reads) clashes. -/
def tight : GDCfg Nat Nat Nat where
  d := 2
  hd := by decide
  n := 3
  f := af
  g := ag
  clash i _ _ := decide (i = 0)
  clash_sound i v s h j h1 h2 h3 := by
    have hi : i ≠ 0 := by simpa using h
    obtain rfl : j = 2 := by omega
    simp [af, ag, hi]

/-- The replay of the tight guard records the exit at item 0, so the stale speculation of
`depth_needs_win` is not committed. -/
theorem tight_exits :
    firstExit (outcomes (dpipeX tight 1) (fun _ => ((fun _ => 0), fun _ => 0))) = some 0 := by
  simp [dpipeX, diterX, outcomes, firstExit, tight]

end PsyncLoop.DepthExit

#print axioms PsyncLoop.DepthExit.gd_correct
#print axioms PsyncLoop.DepthExit.ofDCfg_step
#print axioms PsyncLoop.DepthExit.udepth_checked_correct
#print axioms PsyncLoop.DepthExit.depth_exits_commit
#print axioms PsyncLoop.DepthExit.tight_exits
