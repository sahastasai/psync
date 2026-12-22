import LoopBuffer

/-! A stamped-window commit. Stamp freshness and the semantic exit are separate obligations.
The sliding transition is `stampSlide_eq_recover` below; epoch bumps from foreign writes
are LoopStampBump, and the counter's own write sites are LoopStampCounter. -/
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
    bstep (wCfg 1) 0 now 0 = 5 ∧
    stampCommit (wCfg 1) 0 now 0 0 (specLayers (wCfg 1) 0 1 old) 0 ≠ bstep (wCfg 1) 0 now 0 := by
  intro old now
  refine pins_ne ?_ (by decide)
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

/-- The stamped sliding runtime: `slide` when the window's epoch is current; otherwise run
item `a` as `recover` does and re-speculate a fresh window at epoch `v`. -/
noncomputable def stampSlide (c : OpCfg Loc Val) (w : Nat) : Nat → Nat → Nat → Nat →
    List (Buf Loc Val) → State Loc Val → State Loc Val
  | _, 0, _, _, _, s => s
  | a, m + 1, v, stamp, ls, s =>
    if stamp = v then
      match (guardX c a).exit s with
      | none =>
        let s' := view (ls.headD fun _ => none) s
        let ls' := ls.tail
        stampSlide c w (a + 1) m v stamp
          (if ls'.length < min (w + 1) m then
            ls' ++ [bufRun (guardX c (a + 1 + ls'.length)).op (fun _ => none) (viewThrough ls' s')]
          else ls') s'
      | some _ =>
        let t := (c.r a).run ((c.p a).run s)
        stampSlide c w (a + 1) m v v (specLayers c (a + 1) (min (w + 1) m) t) t
    else
      let t := match (guardX c a).exit s with
        | none => (guardX c a).op.run s
        | some _ => (c.r a).run ((c.p a).run s)
      stampSlide c w (a + 1) m v v (specLayers c (a + 1) (min (w + 1) m) t) t

/-- **Stamped sliding window = recover**, from any window satisfying `SInv`. -/
theorem stampSlide_eq_recover (c : OpCfg Loc Val) (w : Nat) :
    ∀ m a s v stamp ls, SInv c w a m s v stamp ls →
      stampSlide c w a m v stamp ls s = recover c a m s
  | 0, _, _, _, _, _, _ => rfl
  | m + 1, a, s, v, stamp, ls, h => by
    by_cases hs : stamp = v
    · subst hs
      obtain rfl := h.2 rfl
      rw [show min (w + 1) (m + 1) = min w m + 1 by omega]
      have hv : view (bufRun (guardX c a).op (fun _ => none) s) s = (guardX c a).op.run s :=
        view_bufRun _ _ _
      simp only [stampSlide, ↓reduceIte, specLayers, recover, List.tail, List.headD]
      cases (guardX c a).exit s with
      | none =>
        simp only; rw [hv, length_specLayers]
        split
        · rw [← specLayers_snoc c (min w m) (a + 1), show min w m + 1 = min (w + 1) m by omega]
          exact stampSlide_eq_recover c w m (a + 1) _ _ _ _ (stampWindow_init c w (a + 1) m _ _)
        · rw [show min w m = min (w + 1) m by omega]
          exact stampSlide_eq_recover c w m (a + 1) _ _ _ _ (stampWindow_init c w (a + 1) m _ _)
      | some _ =>
        exact stampSlide_eq_recover c w m (a + 1) _ _ _ _ (stampWindow_init c w (a + 1) m _ _)
    · simp only [stampSlide, hs, ↓reduceIte, recover]
      exact stampSlide_eq_recover c w m (a + 1) _ _ _ _ (stampWindow_init c w (a + 1) m _ _)

/-- **A stamped sliding window is correct** from any `SInv` window, fresh or stale. -/
theorem stampSlide_correct (c : OpCfg Loc Val) (w k : Nat) (hk : k ≤ c.n) (s : State Loc Val)
    (v stamp : Nat) (ls : List (Buf Loc Val)) (h : SInv c w 0 k s v stamp ls) :
    stampSlide c w 0 k v stamp ls s = run (opSpec c) k s := by
  rw [stampSlide_eq_recover c w k 0 s v stamp ls h, recover_correct c k hk]

/-- Composed mutant: `slide` ignores stamps. On the bumped window of the probe above (`SInv`
holds with stamp 0 < epoch 1) it commits 1, while `stampSlide` and the loop give 5. -/
theorem slide_ignores_stamp_breaks :
    let old : State Nat Nat := fun l => if l = 0 then 0 else 1
    let now : State Nat Nat := fun l => if l = 0 then 4 else 1
    SInv (wCfg 1) 0 0 1 now 1 0 (specLayers (wCfg 1) 0 1 old) ∧
    slide (wCfg 1) 0 0 1 (specLayers (wCfg 1) 0 1 old) now 0 = 1 ∧
    stampSlide (wCfg 1) 0 0 1 1 0 (specLayers (wCfg 1) 0 1 old) now 0 = 5 ∧
    slide (wCfg 1) 0 0 1 (specLayers (wCfg 1) 0 1 old) now 0 ≠
      stampSlide (wCfg 1) 0 0 1 1 0 (specLayers (wCfg 1) 0 1 old) now 0 := by
  intro old now
  refine pins_ne' ?_ (by decide)
  have quiet : (guardX (wCfg 1) 0).exit now = none :=
    (guardX_exit_none (wCfg 1) 0 now).2 (by
      funext l
      simp only [wCfg, wPre]
      split
      · subst_vars; simp [now]
      · rfl)
  refine ⟨stampWindow_bump _ 0 0 1 now 0 0 _ (Nat.le_refl 0), ?_, ?_⟩
  · simp only [slide, quiet, List.headD]
    simp [specLayers, view, bufRun, guardX, widenR, wCfg, wRest, old, now]
  · simp only [stampSlide, show (0 : Nat) ≠ 1 by decide, ↓reduceIte, quiet]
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
/-- info: 'PsyncLoop.stampSlide_eq_recover' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in
#print axioms PsyncLoop.stampSlide_eq_recover
/-- info: 'PsyncLoop.stampSlide_correct' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in
#print axioms PsyncLoop.stampSlide_correct
/-- info: 'PsyncLoop.slide_ignores_stamp_breaks' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in
#print axioms PsyncLoop.slide_ignores_stamp_breaks
