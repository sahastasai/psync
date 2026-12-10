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
    bstep (wCfg 1) 0 s0 0 = 5 ∧ throughStep (wCfg 1) 0 s0 0 = 8 := by
  intro s0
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
    set0.run (fun _ => 0) 0 = 7 := by
  simp [view, bufRunRW, set0]

end PsyncLoop

#print axioms PsyncLoop.buffered_correct
#print axioms PsyncLoop.buffered_eq_recover
#print axioms PsyncLoop.through_breaks
#print axioms PsyncLoop.bufRun_support
#print axioms PsyncLoop.underbuffer_breaks
