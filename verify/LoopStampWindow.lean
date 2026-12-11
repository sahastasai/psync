import LoopBuffer

/-! A stamped-window commit. Stamp freshness and the semantic exit are separate obligations.
The sliding transition and counter-maintenance proof remain open. -/
namespace PsyncLoop
open Psync
variable {Loc Val : Type}

/-- A uniform epoch for the window; an old window may contain arbitrary buffers. -/
def SInv (c : OpCfg Loc Val) (w a m : Nat) (s : State Loc Val)
    (v stamp : Nat) (ls : List (Buf Loc Val)) : Prop :=
  stamp ≤ v ∧ (stamp = v → ls = specLayers c a (min (w + 1) m) s)

/-- Commit only with both a fresh epoch and a silent semantic exit; otherwise recover. -/
noncomputable def stampCommit (c : OpCfg Loc Val) (a : Nat) (s : State Loc Val)
    (v stamp : Nat) (ls : List (Buf Loc Val)) : State Loc Val :=
  if stamp = v then
    match (guardX c a).exit s with
    | none => view (ls.headD fun _ => none) s
    | some _ => (c.r a).run ((c.p a).run s)
  else (c.r a).run ((c.p a).run s)

/-- The local `step_ok`: stale windows recover; fresh windows use a checked head. -/
theorem stampCommit_eq (c : OpCfg Loc Val) (w a m : Nat) (ha : a < c.n)
    (s : State Loc Val) (v stamp : Nat) (ls : List (Buf Loc Val))
    (h : SInv c w a (m + 1) s v stamp ls) :
    stampCommit c a s v stamp ls = bstep c a s := by
  have orig : bstep c a s = (c.r a).run ((c.p a).run s) := by
    simpa [bufStep, opSpec, ha] using bufStep_eq c a s
  unfold stampCommit
  split
  · rename_i he
    rw [h.2 he, show min (w + 1) (m + 1) = min w m + 1 by omega]
    simp only [specLayers, List.headD]
    rw [bstep_eq]
    cases (guardX c a).exit s with
    | none => exact view_bufRun _ _ _
    | some _ => rfl
  · exact orig.symm

/-- Constructing a window establishes freshness at any starting epoch. -/
theorem stampWindow_init (c : OpCfg Loc Val) (w a m : Nat) (s : State Loc Val) (v : Nat) :
    SInv c w a m s v v (specLayers c a (min (w + 1) m) s) :=
  ⟨Nat.le_refl _, fun _ => rfl⟩

/-- A bump invalidates every layer of an older uniform-epoch window, regardless of its contents. -/
theorem stampWindow_bump (c : OpCfg Loc Val) (w a m : Nat) (s : State Loc Val)
    (v stamp : Nat) (ls : List (Buf Loc Val)) (h : stamp ≤ v) :
    SInv c w a m s (v + 1) stamp ls :=
  ⟨by omega, fun e => by omega⟩

/-- Missed-bump probe: accumulator changed from 0 to 4, but its prefetched layer still has
stamp 0. The prefix is silent in both states; accepting that stamp commits 1 instead of 5. -/
theorem stampCommit_stale_breaks :
    let old : State Nat Nat := fun l => if l = 0 then 0 else 1
    let now : State Nat Nat := fun l => if l = 0 then 4 else 1
    stampCommit (wCfg 1) 0 now 0 0 (specLayers (wCfg 1) 0 1 old) 0 = 1 ∧
    bstep (wCfg 1) 0 now 0 = 5 := by
  intro old now
  have quiet : (guardX (wCfg 1) 0).exit now = none :=
    (guardX_exit_none (wCfg 1) 0 now).2 (by
      funext l
      simp only [wCfg, wPre]
      split
      · subst_vars; simp [now]
      · rfl)
  constructor
  · rw [stampCommit, if_pos rfl, quiet]
    simp [specLayers, view, bufRun, guardX, widenR, wCfg, wRest, old, now]
  · rw [bstep_eq, quiet]
    simp [guardX, widenR, wCfg, wRest, now]
end PsyncLoop

/-- info: 'PsyncLoop.stampCommit_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in
#print axioms PsyncLoop.stampCommit_eq
/-- info: 'PsyncLoop.stampWindow_init' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in
#print axioms PsyncLoop.stampWindow_init
/-- info: 'PsyncLoop.stampWindow_bump' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in
#print axioms PsyncLoop.stampWindow_bump
/-- info: 'PsyncLoop.stampCommit_stale_breaks' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in
#print axioms PsyncLoop.stampCommit_stale_breaks
