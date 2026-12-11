import LoopRecover

/-!
# Write-buffered speculation (P3)

`recover` re-runs a fired item on the state *before* it, so a write-through runtime must save that
state. Here the speculative rest writes into a buffer `b : Loc → Option Val`; it reads through the
buffer (`view b s`), and the base state is not touched until the exit is known. A silent exit
commits the buffer; a fired exit drops it and runs the item as written on the untouched base.

* `view_bufRun`: committing a buffered run is the run itself.
* `bstep_eq`: the buffered step is `recover`'s step, so `buffered = recover` (`buffered_eq_recover`)
  and `buffered_correct` follows with no saved-state obligation.
* `through_breaks` (mutant): writing through and then re-running on the overwritten state gives 8,
  not the loop's 5.
* `bufRun_support`: an item's buffer holds an entry exactly at its write set, so a runtime needs
  `|W|` slots per item; `underbuffer_breaks` (mutant) keeps only read-and-written locations and
  loses a write-only one.
* `bufChain`, `view_bufChain`, `bufChain_support`: pipelined items share one uncommitted buffer;
  committing it once is the items in order, with entries at the union of write sets;
  `stale_chain_breaks` (mutant) reads the base and loses the earlier write.
* `specLayers`, `scan`, `pipe`: one layer per item; commit in order, and on a fired exit at item
  `a` drop layers `≥ a`, run `a` as written, re-speculate the rest. `pipe_eq_recover`, so
  `pipe_correct` holds from any state; `keep_layers_breaks` (mutant) keeps the later layers and
  gives 4, not 6.
* `bufLane`: the buffered loop as a `LaneInv` (iterations are steps; an item's commit-or-discard
  is the step). Its invariant is `True`: no prefetch-freshness or independence premise is needed,
  so `bufLane_correct` holds from any state. `throughLane_breaks` (mutant): the write-through step
  fails `step_ok` at a reachable state.
-/

namespace PsyncLoop
open Psync

variable {Loc Val : Type}

/-- Pending writes; `none` means "read the base state". -/
abbrev Buf (Loc Val : Type) := Loc → Option Val

/-- The state seen through the buffer. -/
def view (b : Buf Loc Val) (s : State Loc Val) : State Loc Val := fun l => (b l).getD (s l)

open Classical in
/-- Run `o` on the buffered view; its writes go to the buffer, never to `s`. -/
noncomputable def bufRun (o : Op Loc Val) (b : Buf Loc Val) (s : State Loc Val) : Buf Loc Val :=
  fun l => if o.W l then some (o.run (view b s) l) else b l

theorem view_bufRun (o : Op Loc Val) (b : Buf Loc Val) (s : State Loc Val) :
    view (bufRun o b s) s = o.run (view b s) := by
  funext l
  by_cases hw : o.W l
  · simp [view, bufRun, hw]
  · simp only [view, bufRun, if_neg hw]; exact (o.frame (view b s) l hw).symm

/-- One item: speculate into an empty buffer; commit if silent, else discard and re-run on `s`. -/
noncomputable def bstep (c : OpCfg Loc Val) (a : Nat) (s : State Loc Val) : State Loc Val :=
  let b := bufRun (guardX c a).op (fun _ => none) s
  match (guardX c a).exit s with
  | none => view b s
  | some _ => (c.r a).run ((c.p a).run s)

theorem bstep_eq (c : OpCfg Loc Val) (a : Nat) (s : State Loc Val) :
    bstep c a s = match (guardX c a).exit s with
      | none => (guardX c a).op.run s
      | some _ => (c.r a).run ((c.p a).run s) := by
  simp only [bstep, view_bufRun]; rfl

/-- Items `a, …, a+m-1`, each buffered. -/
noncomputable def buffered (c : OpCfg Loc Val) : Nat → Nat → State Loc Val → State Loc Val
  | _, 0, s => s
  | a, m + 1, s => buffered c (a + 1) m (bstep c a s)

theorem buffered_eq_recover (c : OpCfg Loc Val) :
    ∀ m a s, buffered c a m s = recover c a m s
  | 0, _, _ => rfl
  | m + 1, a, s => by
    simp only [buffered, recover, bstep_eq]; exact buffered_eq_recover c m (a + 1) _

/-- **Buffered speculation is correct from any state**, with nothing saved before an item. -/
theorem buffered_correct (c : OpCfg Loc Val) (k : Nat) (hk : k ≤ c.n) (s : State Loc Val) :
    buffered c 0 k s = run (opSpec c) k s := by
  rw [buffered_eq_recover, recover_correct c k hk]

/-- Mutant: write through, then on a fired exit re-run the item on the overwritten state. -/
noncomputable def throughStep (c : OpCfg Loc Val) (a : Nat) (s : State Loc Val) : State Loc Val :=
  let t := (guardX c a).op.run s
  match (guardX c a).exit s with
  | none => t
  | some _ => (c.r a).run ((c.p a).run t)

/-- On `wCfg 1` with a stale slot (3, input 5) the exit fires; buffering gives the loop's 5,
writing through gives 8 (the stale 3 is added twice over). -/
theorem through_breaks :
    let s0 : State Nat Nat := fun l => if l = 1 then 5 else if l = 2 then 3 else 0
    (guardX (wCfg 1) 0).exit s0 = some 0 ∧
    bstep (wCfg 1) 0 s0 0 = 5 ∧ throughStep (wCfg 1) 0 s0 0 = 8 ∧
    bstep (wCfg 1) 0 s0 0 ≠ throughStep (wCfg 1) 0 s0 0 := by
  intro s0
  refine pins_ne' ?_ (by decide)
  have hx : (guardX (wCfg 1) 0).exit s0 = some 0 := by
    have hne : (wPre 0).run s0 ≠ s0 := by
      intro e; have := congrFun e 2; simp [wPre, s0] at this
    cases he : (guardX (wCfg 1) 0).exit s0 with
    | none => exact absurd ((guardX_exit_none (wCfg 1) 0 s0).1 he) hne
    | some e => simp only [guardX] at he; split at he <;> simp_all
  refine ⟨hx, ?_, ?_⟩
  · rw [bstep_eq, hx]; simp [wCfg, wPre, wRest, s0]
  · simp only [throughStep, hx]; simp [guardX, widenR, wCfg, wPre, wRest, s0]

/-! ## Footprint: the buffer holds exactly the write set -/

/-- A location is buffered after one item iff the item writes it: capacity `|W|` suffices. -/
theorem bufRun_support (o : Op Loc Val) (s : State Loc Val) (l : Loc) :
    (bufRun o (fun _ => none) s l).isSome ↔ o.W l := by
  by_cases hw : o.W l <;> simp [bufRun, hw]

/-- Under-buffer mutant: keep only writes to locations the item also reads. -/
noncomputable def bufRunRW (o : Op Loc Val) (b : Buf Loc Val) (s : State Loc Val) : Buf Loc Val :=
  open Classical in fun l => if o.R l ∧ o.W l then some (o.run (view b s) l) else b l

/-- Write-only op: `loc 0 := 7`, reads nothing. -/
def set0 : Op Nat Nat where
  run s l := if l = 0 then 7 else s l
  R _ := False
  W l := l = 0
  frame s l h := by simp [h]
  local_dep s s' _ l hl := by simp [hl]

/-- Dropping the write-only location loses the write: committed view 0, the op gives 7. -/
theorem underbuffer_breaks :
    view (bufRunRW set0 (fun _ => none) (fun _ => 0)) (fun _ => 0) 0 = 0 ∧
    set0.run (fun _ => 0) 0 = 7 ∧
    view (bufRunRW set0 (fun _ => none) (fun _ => 0)) (fun _ => 0) 0 ≠ set0.run (fun _ => 0) 0 := by
  refine pins_ne ?_ (by decide)
  simp [view, bufRunRW, set0]

/-! ## The buffered loop as a member of the family

The steps are the loop's iterations; step `i` is item `i` buffered, committed or discarded
(`bstep`). Unlike `opLane`, whose `Inv` is "every later prefetch is fresh", the buffered step
equals the spec's at every state, so `Inv` is `True` and `Init` asks nothing. -/

/-- Iteration `i` of the buffered runtime; past the bound it does nothing, like `opSpec`. -/
noncomputable def bufStep (c : OpCfg Loc Val) (i : Nat) (s : State Loc Val) : State Loc Val :=
  if i < c.n then bstep c i s else s

/-- The buffered step is the loop's iteration, at every state. -/
theorem bufStep_eq (c : OpCfg Loc Val) (i : Nat) (s : State Loc Val) :
    bufStep c i s = opSpec c i s := by
  unfold bufStep
  split
  · rename_i hi; rw [bstep_eq]; exact recover_step c i hi s
  · rename_i hi; simp [opSpec, hi]

/-- The buffered loop lane: no invariant beyond `True`. -/
noncomputable def bufLane (Loc Val : Type) : LaneInv where
  Config := OpCfg Loc Val
  World _ := State Loc Val
  spec := opSpec
  model := bufStep
  impl := bufStep
  Init _ _ := True
  Inv _ _ _ := True
  init_inv _ _ _ := trivial
  keep _ _ _ _ := trivial
  step_ok c i s _ := bufStep_eq c i s
  gen_ok _ _ _ _ := rfl

/-- $$\mathrm{run}(\mathrm{bufStep}_c, k, s) = \mathrm{run}(\mathrm{opSpec}_c, k, s)$$

**The family theorem for the buffered loop**, from any state and for any number of steps. -/
theorem bufLane_correct (c : OpCfg Loc Val) (k : Nat) (s : State Loc Val) :
    run (bufStep c) k s = run (opSpec c) k s :=
  family_inv (bufLane Loc Val) c k s trivial

/-- Mutant: with the write-through step as the model, `step_ok` fails (even under `Inv = True`):
at `through_breaks`'s state the spec gives 5 and the model 8. -/
theorem throughLane_breaks :
    ∃ s : State Nat Nat, throughStep (wCfg 1) 0 s ≠ opSpec (wCfg 1) 0 s := by
  obtain ⟨_, h5, h8, _⟩ := through_breaks
  refine ⟨fun l => if l = 1 then 5 else if l = 2 then 3 else 0, fun e => ?_⟩
  have h := congrFun e 0
  rw [h8, ← bufStep_eq, bufStep, if_pos (by decide : 0 < (wCfg 1).n), h5] at h
  exact absurd h (by decide)

/-! ## Pipelining: later items speculate through earlier uncommitted buffers

The rewrite issues item `i+1`'s reads before item `i` commits. With one shared buffer, item `i+1`
reads through item `i`'s pending writes, so nothing needs to commit between items. -/

/-- Items `os` buffered in order into one buffer, none committed. -/
noncomputable def bufChain (os : List (Op Loc Val)) (b : Buf Loc Val) (s : State Loc Val) :
    Buf Loc Val :=
  os.foldl (fun b o => bufRun o b s) b

/-- Committing the chain once is running the items in order on the committed view. -/
theorem view_bufChain (os : List (Op Loc Val)) (b : Buf Loc Val) (s : State Loc Val) :
    view (bufChain os b s) s = os.foldl (fun t o => o.run t) (view b s) := by
  induction os generalizing b with
  | nil => rfl
  | cons o os ih => simp only [bufChain, List.foldl] at ih ⊢; rw [ih, view_bufRun]

/-- The chain's buffer holds an entry exactly at the union of the items' write sets. -/
theorem bufChain_support (os : List (Op Loc Val)) (s : State Loc Val) (l : Loc) :
    (bufChain os (fun _ => none) s l).isSome ↔ ∃ o ∈ os, o.W l := by
  suffices ∀ b : Buf Loc Val, (bufChain os b s l).isSome ↔ (b l).isSome ∨ ∃ o ∈ os, o.W l by
    simpa using this (fun _ => none)
  induction os with
  | nil => simp [bufChain]
  | cons o os ih =>
    intro b; simp only [bufChain, List.foldl] at ih ⊢; rw [ih]
    by_cases hw : o.W l <;> simp [bufRun, hw]

/-- Stale-pipeline mutant: the later item reads the base state, not the earlier item's buffer. -/
noncomputable def bufRunStale (o : Op Loc Val) (b : Buf Loc Val) (s : State Loc Val) :
    Buf Loc Val :=
  open Classical in fun l => if o.W l then some (o.run s l) else b l

/-- `loc 1 := loc 0`. -/
def copy01 : Op Nat Nat where
  run s l := if l = 1 then s 0 else s l
  R l := l = 0
  W l := l = 1
  frame s l h := by simp [h]
  local_dep s s' h l hl := by simp [hl, h 0 rfl]

/-- `set0` then `copy01`: the chain gives `loc 1 = 7` (the loop as written); reading the stale
base gives 0. -/
theorem stale_chain_breaks :
    view (bufChain [set0, copy01] (fun _ => none) (fun _ => 0)) (fun _ => 0) 1 = 7 ∧
    view (bufRunStale copy01 (bufRun set0 (fun _ => none) (fun _ => 0)) (fun _ => 0))
      (fun _ => 0) 1 = 0 ∧
    view (bufChain [set0, copy01] (fun _ => none) (fun _ => 0)) (fun _ => 0) 1 ≠
      view (bufRunStale copy01 (bufRun set0 (fun _ => none) (fun _ => 0)) (fun _ => 0))
        (fun _ => 0) 1 := by
  refine pins_ne ?_ (by decide)
  rw [view_bufChain]
  simp [view, bufRunStale, set0, copy01]

/-! ## Pipelined discard: one layer per item

Each item speculates into its own layer, reading through the layers below it. The runtime then
commits layers in order; when item `a`'s exit fires on the committed state, it drops layers `≥ a`,
runs `a` as written, and re-speculates the rest from the true state. -/

/-- Items `a, …, a+m-1` speculated in layers, each over the view through the ones below. -/
noncomputable def specLayers (c : OpCfg Loc Val) : Nat → Nat → State Loc Val → List (Buf Loc Val)
  | _, 0, _ => []
  | a, m + 1, t =>
    let b := bufRun (guardX c a).op (fun _ => none) t
    b :: specLayers c (a + 1) m (view b t)

/-- Commit layers in order; on a fired exit drop this and later layers, recover, re-speculate. -/
noncomputable def scan (c : OpCfg Loc Val) : Nat → Nat → List (Buf Loc Val) → State Loc Val →
    State Loc Val
  | _, 0, _, s => s
  | a, m + 1, ls, s =>
    match (guardX c a).exit s with
    | none => scan c (a + 1) m ls.tail (view (ls.headD fun _ => none) s)
    | some _ =>
      let t := (c.r a).run ((c.p a).run s)
      scan c (a + 1) m (specLayers c (a + 1) m t) t

/-- The pipelined runtime: speculate all items, then scan. -/
noncomputable def pipe (c : OpCfg Loc Val) (a m : Nat) (s : State Loc Val) : State Loc Val :=
  scan c a m (specLayers c a m s) s

theorem pipe_eq_recover (c : OpCfg Loc Val) :
    ∀ m a s, pipe c a m s = recover c a m s
  | 0, _, _ => rfl
  | m + 1, a, s => by
    have hv : view (bufRun (guardX c a).op (fun _ => none) s) s = (guardX c a).op.run s :=
      view_bufRun _ _ _
    simp only [pipe, specLayers, scan, recover, List.tail, List.headD]
    cases (guardX c a).exit s with
    | none => simp only; rw [hv]; exact pipe_eq_recover c m (a + 1) _
    | some _ => exact pipe_eq_recover c m (a + 1) _

/-- **Pipelined discard is correct from any state.** -/
theorem pipe_correct (c : OpCfg Loc Val) (k : Nat) (hk : k ≤ c.n) (s : State Loc Val) :
    pipe c 0 k s = run (opSpec c) k s := by
  rw [pipe_eq_recover, recover_correct c k hk]

/-- The bound in `pipe_correct` is needed: `pipe` is `recover` (`pipe_eq_recover`), so the
counterexample of `recover_needs_bound` (`wCfg 0`, input 5) breaks it too. -/
theorem pipe_needs_bound :
    let s0 : State Nat Nat := fun l => if l = 1 then 5 else 0
    pipe (wCfg 0) 0 1 s0 0 = 5 ∧ run (opSpec (wCfg 0)) 1 s0 0 = 0 := by
  intro s0
  have h := recover_needs_bound
  rw [pipe_eq_recover]
  exact ⟨h.1, h.2⟩

/-- Mutant: on a fired exit, recover the item but keep the later layers speculated from the
wrong state. -/
noncomputable def scanKeep (c : OpCfg Loc Val) : Nat → Nat → List (Buf Loc Val) → State Loc Val →
    State Loc Val
  | _, 0, _, s => s
  | a, m + 1, ls, s =>
    match (guardX c a).exit s with
    | none => scanKeep c (a + 1) m ls.tail (view (ls.headD fun _ => none) s)
    | some _ => scanKeep c (a + 1) m ls.tail ((c.r a).run ((c.p a).run s))

/-- On `wCfg 2`, slot 0 stale (3, input 5), slot 1 fresh (1): the loop gives 6; keeping item 1's
layer, speculated over the stale 3, gives 4. -/
theorem keep_layers_breaks :
    let s0 : State Nat Nat := fun l => if l = 1 then 5 else if l = 2 then 3 else
      if l = 4 ∨ l = 5 then 1 else 0
    pipe (wCfg 2) 0 2 s0 0 = 6 ∧
    scanKeep (wCfg 2) 0 2 (specLayers (wCfg 2) 0 2 s0) s0 0 = 4 ∧
    pipe (wCfg 2) 0 2 s0 0 ≠ scanKeep (wCfg 2) 0 2 (specLayers (wCfg 2) 0 2 s0) s0 0 := by
  intro s0
  refine pins_ne ?_ (by decide)
  have fire : ∀ i s, (wPre i).run s ≠ s → (guardX (wCfg 2) i).exit s = some i := by
    intro i s hne
    cases he : (guardX (wCfg 2) i).exit s with
    | none => exact absurd ((guardX_exit_none (wCfg 2) i s).1 he) hne
    | some e => simp only [guardX] at he; split at he <;> simp_all
  have quiet : ∀ i s, (wPre i).run s = s → (guardX (wCfg 2) i).exit s = none :=
    fun i s h => (guardX_exit_none (wCfg 2) i s).2 h
  have h0 : (guardX (wCfg 2) 0).exit s0 = some 0 :=
    fire 0 s0 (fun e => by have := congrFun e 2; simp [wPre, s0] at this)
  constructor
  · rw [pipe_correct (wCfg 2) 2 (by decide)]
    simp [run, opSpec, wCfg, wPre, wRest, s0]
  · simp only [specLayers, scanKeep, h0, List.tail, List.headD]
    rw [quiet 1 _ (by
      funext l; simp only [wPre]; split
      · subst_vars; simp [wCfg, wPre, wRest, s0]
      · rfl)]
    simp [view, bufRun, guardX, widenR, wCfg, wPre, wRest, s0]

/-! ## A bounded window of layers

`pipe` speculates all `m` items. A runtime with room for `w + 1` layers speculates a window of
`min (w+1) m` items from the committed state, scans it, and repeats from the result. -/

/-- Recovery is a fold over the items, so it splits at any point. -/
theorem recover_add (c : OpCfg Loc Val) :
    ∀ k a m s, recover c a (k + m) s = recover c (a + k) m (recover c a k s)
  | 0, a, m, s => by simp [recover]
  | k + 1, a, m, s => by
    rw [show k + 1 + m = (k + m) + 1 by omega]
    simp only [recover]
    rw [recover_add c k (a + 1) m, show a + 1 + k = a + (k + 1) by omega]

/-- At most `w + 1` speculated layers in flight: pipe one window, then the rest. -/
noncomputable def pipeW (c : OpCfg Loc Val) (w a m : Nat) (s : State Loc Val) : State Loc Val :=
  if m = 0 then s else pipeW c w (a + min (w + 1) m) (m - min (w + 1) m) (pipe c a (min (w + 1) m) s)
termination_by m
decreasing_by omega

theorem pipeW_eq_recover (c : OpCfg Loc Val) (w : Nat) :
    ∀ m a s, pipeW c w a m s = recover c a m s := by
  intro m
  induction m using Nat.strongRecOn with
  | _ m ih =>
    intro a s
    rw [pipeW]
    split
    · subst_vars; rfl
    · rw [ih _ (by omega), pipe_eq_recover, ← recover_add, Nat.add_sub_of_le (Nat.min_le_right _ _)]

/-- **A bounded window is correct from any state**, for every window size. -/
theorem pipeW_correct (c : OpCfg Loc Val) (w k : Nat) (hk : k ≤ c.n) (s : State Loc Val) :
    pipeW c w 0 k s = run (opSpec c) k s := by
  rw [pipeW_eq_recover, recover_correct c k hk]

/-- The bound in `pipeW_correct` is needed for every window size. -/
theorem pipeW_needs_bound (w : Nat) :
    let s0 : State Nat Nat := fun l => if l = 1 then 5 else 0
    pipeW (wCfg 0) w 0 1 s0 0 = 5 ∧ run (opSpec (wCfg 0)) 1 s0 0 = 0 := by
  intro s0
  rw [pipeW_eq_recover]
  exact recover_needs_bound

/-- Mutant: each window's layers are speculated from the loop's start state `s0`, not from the
state the previous window committed. -/
noncomputable def pipeWStale (c : OpCfg Loc Val) (w : Nat) (s0 : State Loc Val) (a m : Nat)
    (s : State Loc Val) : State Loc Val :=
  if m = 0 then s else
    pipeWStale c w s0 (a + min (w + 1) m) (m - min (w + 1) m)
      (scan c a (min (w + 1) m) (specLayers c a (min (w + 1) m) s0) s)
termination_by m
decreasing_by omega

/-- `keep_layers_breaks`'s state with window 1 (`w = 0`): the loop gives 6; item 1's layer,
speculated over the start state rather than the committed one, adds 1 to accumulator 0 and gives 1. -/
theorem stale_window_breaks :
    let s0 : State Nat Nat := fun l => if l = 1 then 5 else if l = 2 then 3 else
      if l = 4 ∨ l = 5 then 1 else 0
    pipeW (wCfg 2) 0 0 2 s0 0 = 6 ∧ pipeWStale (wCfg 2) 0 s0 0 2 s0 0 = 1 ∧
    pipeW (wCfg 2) 0 0 2 s0 0 ≠ pipeWStale (wCfg 2) 0 s0 0 2 s0 0 := by
  intro s0
  refine pins_ne ?_ (by decide)
  have fire : ∀ i s, (wPre i).run s ≠ s → (guardX (wCfg 2) i).exit s = some i := by
    intro i s hne
    cases he : (guardX (wCfg 2) i).exit s with
    | none => exact absurd ((guardX_exit_none (wCfg 2) i s).1 he) hne
    | some e => simp only [guardX] at he; split at he <;> simp_all
  have h0 : (guardX (wCfg 2) 0).exit s0 = some 0 :=
    fire 0 s0 (fun e => by have := congrFun e 2; simp [wPre, s0] at this)
  constructor
  · rw [pipeW_correct (wCfg 2) 0 2 (by decide)]
    simp [run, opSpec, wCfg, wPre, wRest, s0]
  · rw [pipeWStale, if_neg (by decide), pipeWStale, if_neg (by decide), pipeWStale,
      if_pos (by decide)]
    simp only [show min (0 + 1) 2 = 1 by decide, show (2 : Nat) - 1 = 1 by decide,
      show min (0 + 1) 1 = 1 by decide, show (0 : Nat) + 1 = 1 by decide]
    simp only [specLayers, scan, h0, List.headD]
    rw [(guardX_exit_none (wCfg 2) 1 _).2 (by
      funext l; simp only [wCfg, wPre]; split
      · subst_vars; simp [wRest, s0]
      · rfl)]
    simp [view, bufRun, guardX, widenR, wCfg, wPre, wRest, s0]

/-! ## A sliding window of layers

`pipeW` speculates a whole window, scans it, then speculates the next. A sliding window keeps up to
`w + 1` layers and, each time the bottom layer commits, speculates one more item on top, reading
through the layers still in flight. A fired exit drops the window and refills it from the true
state. -/

/-- The view through layers, bottom first. -/
noncomputable def viewThrough : List (Buf Loc Val) → State Loc Val → State Loc Val
  | [], t => t
  | b :: ls, t => viewThrough ls (view b t)

theorem length_specLayers (c : OpCfg Loc Val) : ∀ m a t, (specLayers c a m t).length = m
  | 0, _, _ => rfl
  | m + 1, a, t => by simp [specLayers, length_specLayers c m]

/-- Speculating one more item on top of a window = speculating the longer window. -/
theorem specLayers_snoc (c : OpCfg Loc Val) : ∀ m a t,
    specLayers c a (m + 1) t = specLayers c a m t ++
      [bufRun (guardX c (a + m)).op (fun _ => none) (viewThrough (specLayers c a m t) t)]
  | 0, a, t => by simp [specLayers, viewThrough]
  | m + 1, a, t => by
    have h : ∀ a m t, specLayers c a (m + 1) t = bufRun (guardX c a).op (fun _ => none) t ::
        specLayers c (a + 1) m (view (bufRun (guardX c a).op (fun _ => none) t) t) :=
      fun _ _ _ => rfl
    rw [h a (m + 1), specLayers_snoc c m (a + 1), h a m]
    simp only [viewThrough, List.cons_append, show a + 1 + m = a + (m + 1) by omega]

/-- The sliding runtime. `ls` holds the layers of items `a, a+1, …`; `m` items remain. -/
noncomputable def slide (c : OpCfg Loc Val) (w : Nat) : Nat → Nat → List (Buf Loc Val) →
    State Loc Val → State Loc Val
  | _, 0, _, s => s
  | a, m + 1, ls, s =>
    match (guardX c a).exit s with
    | none =>
      let s' := view (ls.headD fun _ => none) s
      let ls' := ls.tail
      slide c w (a + 1) m
        (if ls'.length < min (w + 1) m then
          ls' ++ [bufRun (guardX c (a + 1 + ls'.length)).op (fun _ => none) (viewThrough ls' s')]
        else ls') s'
    | some _ =>
      let t := (c.r a).run ((c.p a).run s)
      slide c w (a + 1) m (specLayers c (a + 1) (min (w + 1) m) t) t

/-- Invariant: the window is `specLayers` of the next `min (w+1) m` items over the committed state. -/
theorem slide_eq_recover (c : OpCfg Loc Val) (w : Nat) :
    ∀ m a s, slide c w a m (specLayers c a (min (w + 1) m) s) s = recover c a m s
  | 0, _, _ => rfl
  | m + 1, a, s => by
    rw [show min (w + 1) (m + 1) = min w m + 1 by omega]
    have hv : view (bufRun (guardX c a).op (fun _ => none) s) s = (guardX c a).op.run s :=
      view_bufRun _ _ _
    simp only [slide, specLayers, recover, List.tail, List.headD]
    cases (guardX c a).exit s with
    | none =>
      simp only; rw [hv, length_specLayers]
      split
      · rw [← specLayers_snoc c (min w m) (a + 1), show min w m + 1 = min (w + 1) m by omega]
        exact slide_eq_recover c w m (a + 1) _
      · rw [show min w m = min (w + 1) m by omega]
        exact slide_eq_recover c w m (a + 1) _
    | some _ => exact slide_eq_recover c w m (a + 1) _

/-- **A sliding window is correct from any state**, for every window size. -/
theorem slide_correct (c : OpCfg Loc Val) (w k : Nat) (hk : k ≤ c.n) (s : State Loc Val) :
    slide c w 0 k (specLayers c 0 (min (w + 1) k) s) s = run (opSpec c) k s := by
  rw [slide_eq_recover, recover_correct c k hk]

/-- The bound in `slide_correct` is needed for every window size. -/
theorem slide_needs_bound (w : Nat) :
    let s0 : State Nat Nat := fun l => if l = 1 then 5 else 0
    slide (wCfg 0) w 0 1 (specLayers (wCfg 0) 0 (min (w + 1) 1) s0) s0 0 = 5 ∧ run (opSpec (wCfg 0)) 1 s0 0 = 0 := by
  intro s0
  rw [slide_eq_recover]
  exact recover_needs_bound

/-- Mutant: the refill layer is speculated over the committed state, not through the layers still
in flight. -/
noncomputable def slideStale (c : OpCfg Loc Val) (w : Nat) : Nat → Nat → List (Buf Loc Val) →
    State Loc Val → State Loc Val
  | _, 0, _, s => s
  | a, m + 1, ls, s =>
    match (guardX c a).exit s with
    | none =>
      let s' := view (ls.headD fun _ => none) s
      let ls' := ls.tail
      slideStale c w (a + 1) m
        (if ls'.length < min (w + 1) m then
          ls' ++ [bufRun (guardX c (a + 1 + ls'.length)).op (fun _ => none) s']
        else ls') s'
    | some _ =>
      let t := (c.r a).run ((c.p a).run s)
      slideStale c w (a + 1) m (specLayers c (a + 1) (min (w + 1) m) t) t

/-- Three fresh items of `wCfg 3`, window of two (`w = 1`): the loop sums three slots to 3; the
refilled item 2, speculated past item 1's layer, misses its addition and gives 2. -/
theorem slide_stale_breaks :
    let s0 : State Nat Nat := fun l => if l = 0 then 0 else 1
    slide (wCfg 3) 1 0 3 (specLayers (wCfg 3) 0 (min (1 + 1) 3) s0) s0 0 = 3 ∧
    slideStale (wCfg 3) 1 0 3 (specLayers (wCfg 3) 0 (min (1 + 1) 3) s0) s0 0 = 2 ∧
    slide (wCfg 3) 1 0 3 (specLayers (wCfg 3) 0 (min (1 + 1) 3) s0) s0 0 ≠
      slideStale (wCfg 3) 1 0 3 (specLayers (wCfg 3) 0 (min (1 + 1) 3) s0) s0 0 := by
  intro s0
  refine pins_ne ?_ (by decide)
  have q : ∀ i (s : State Nat Nat), s (3 * i + 2) = s (3 * i + 1) →
      (guardX (wCfg 3) i).exit s = none := fun i s h =>
    (guardX_exit_none (wCfg 3) i s).2 (funext fun l => by
      simp only [wCfg, wPre]; split
      · subst_vars; exact h.symm
      · rfl)
  constructor
  · rw [slide_correct (wCfg 3) 1 3 (by decide)]
    simp [run, opSpec, wCfg, wPre, wRest, s0]
  · simp only [show min (1 + 1) 3 = 2 by decide, specLayers, slideStale, List.tail, List.headD]
    rw [q 0 _ (by simp [s0])]
    simp only [List.length, show min (1 + 1) 2 = 2 by decide]
    rw [if_pos (by decide), q 1 _ (by simp [view, bufRun, guardX, widenR, wCfg, wRest, s0])]
    simp only [List.length, List.tail, List.headD, List.cons_append, List.nil_append,
      show min (1 + 1) 1 = 1 by decide]
    rw [if_neg (by decide),
      q 2 _ (by simp [view, bufRun, guardX, widenR, wCfg, wRest, s0])]
    simp [slideStale, view, bufRun, guardX, widenR, wCfg, wRest, s0]

end PsyncLoop

#print axioms PsyncLoop.buffered_correct
#print axioms PsyncLoop.buffered_eq_recover
#print axioms PsyncLoop.through_breaks
#print axioms PsyncLoop.bufRun_support
#print axioms PsyncLoop.underbuffer_breaks
#print axioms PsyncLoop.bufLane_correct
#print axioms PsyncLoop.throughLane_breaks
#print axioms PsyncLoop.view_bufChain
#print axioms PsyncLoop.bufChain_support
#print axioms PsyncLoop.stale_chain_breaks
#print axioms PsyncLoop.pipe_correct
#print axioms PsyncLoop.pipe_needs_bound
#print axioms PsyncLoop.pipe_eq_recover
#print axioms PsyncLoop.keep_layers_breaks
#print axioms PsyncLoop.recover_add
#print axioms PsyncLoop.pipeW_eq_recover
#print axioms PsyncLoop.pipeW_needs_bound
#print axioms PsyncLoop.pipeW_correct
#print axioms PsyncLoop.stale_window_breaks
#print axioms PsyncLoop.specLayers_snoc
#print axioms PsyncLoop.slide_eq_recover
#print axioms PsyncLoop.slide_needs_bound
#print axioms PsyncLoop.slide_correct
#print axioms PsyncLoop.slide_stale_breaks
