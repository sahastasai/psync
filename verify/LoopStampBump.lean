import LoopStampWindow

/-! Epoch bumps during the run. A foreign write may land before any item and decides from the
state whether to bump (LoopCounter's `d i b s`). The stamped window stays correct when every
write that skips the bump in `s` fixes `s` (`CleanW`, LoopCounter's `Clean` per write site);
an unbumped write that changes the state breaks it. -/
namespace PsyncLoop
open Psync
variable {Loc Val : Type}

/-- Foreign write scheduled before item `a`: a bump flag read from the state, and the write. -/
abbrev Env (Loc Val : Type) := Nat → Option ((State Loc Val → Bool) × (State Loc Val → State Loc Val))

/-- Apply the write scheduled before item `a` to the epoch and the state. -/
def interfere (e : Env Loc Val) (a v : Nat) (s : State Loc Val) : Nat × State Loc Val :=
  match e a with
  | none => (v, s)
  | some (d, f) => (if d s then v + 1 else v, f s)

/-- The loop as written, under the same foreign writes. -/
noncomputable def recoverEnv (c : OpCfg Loc Val) (e : Env Loc Val) :
    Nat → Nat → State Loc Val → State Loc Val
  | _, 0, s => s
  | a, m + 1, s => recoverEnv c e (a + 1) m <|
    let s := (interfere e a 0 s).2
    match (guardX c a).exit s with
    | none => (guardX c a).op.run s
    | some _ => (c.r a).run ((c.p a).run s)

/-- `stampSlide` with the foreign write applied before each item. -/
noncomputable def stampSlideEnv (c : OpCfg Loc Val) (w : Nat) (e : Env Loc Val) :
    Nat → Nat → Nat → Nat → List (Buf Loc Val) → State Loc Val → State Loc Val
  | _, 0, _, _, _, s => s
  | a, m + 1, v0, stamp, ls, s0 =>
    let v := (interfere e a v0 s0).1
    let s := (interfere e a v0 s0).2
    if stamp = v then
      match (guardX c a).exit s with
      | none =>
        let s' := view (ls.headD fun _ => none) s
        let ls' := ls.tail
        stampSlideEnv c w e (a + 1) m v stamp
          (if ls'.length < min (w + 1) m then
            ls' ++ [bufRun (guardX c (a + 1 + ls'.length)).op (fun _ => none) (viewThrough ls' s')]
          else ls') s'
      | some _ =>
        let t := (c.r a).run ((c.p a).run s)
        stampSlideEnv c w e (a + 1) m v v (specLayers c (a + 1) (min (w + 1) m) t) t
    else
      let t := match (guardX c a).exit s with
        | none => (guardX c a).op.run s
        | some _ => (c.r a).run ((c.p a).run s)
      stampSlideEnv c w e (a + 1) m v v (specLayers c (a + 1) (min (w + 1) m) t) t

/-- Counter maintenance: every foreign write bumps the epoch in every state. -/
def AllBump (e : Env Loc Val) : Prop := ∀ a d f, e a = some (d, f) → ∀ s, d s = true

/-- LoopCounter's `Clean` at the schedule: a write may skip the bump in `s` only if it fixes `s`. -/
def CleanW (e : Env Loc Val) : Prop := ∀ a d f, e a = some (d, f) → ∀ s, d s = false → f s = s

theorem AllBump.cleanW {e : Env Loc Val} (he : AllBump e) : CleanW e :=
  fun a d f h s hd => absurd (he a d f h s) (by simp [hd])

/-- A bumped write only stales the window; an unbumped one fixes the state. Either keeps `SInv`. -/
theorem interfere_SInv (c : OpCfg Loc Val) (w a m : Nat) (e : Env Loc Val) (he : CleanW e)
    (s : State Loc Val) (v stamp : Nat) (ls : List (Buf Loc Val))
    (h : SInv c w a m s v stamp ls) :
    SInv c w a m (interfere e a v s).2 (interfere e a v s).1 stamp ls := by
  unfold interfere
  split
  · exact h
  · rename_i d f hb
    cases hd : d s
    · rw [he a d f hb s hd]; exact h
    · exact stampWindow_bump c w a m _ v stamp ls h.1

/-- **Stamped sliding window = the loop under the same foreign writes**, when every write that
skips the bump in a state fixes that state (in particular when all bump, `AllBump.cleanW`). -/
theorem stampSlideEnv_eq_recoverEnv (c : OpCfg Loc Val) (w : Nat) (e : Env Loc Val)
    (he : CleanW e) : ∀ m a s v stamp ls, SInv c w a m s v stamp ls →
      stampSlideEnv c w e a m v stamp ls s = recoverEnv c e a m s
  | 0, _, _, _, _, _, _ => rfl
  | m + 1, a, s0, v0, stamp, ls, h0 => by
    have h := interfere_SInv c w a (m + 1) e he s0 v0 stamp ls h0
    have hs0 : (interfere e a 0 s0).2 = (interfere e a v0 s0).2 := by
      unfold interfere; split <;> rfl
    simp only [stampSlideEnv, recoverEnv, hs0]
    generalize (interfere e a v0 s0).1 = v at h ⊢
    generalize (interfere e a v0 s0).2 = s at h ⊢
    by_cases hs : stamp = v
    · subst hs
      obtain rfl := h.2 rfl
      rw [show min (w + 1) (m + 1) = min w m + 1 by omega]
      have hv : view (bufRun (guardX c a).op (fun _ => none) s) s = (guardX c a).op.run s :=
        view_bufRun _ _ _
      simp only [↓reduceIte, specLayers, List.tail, List.headD]
      cases (guardX c a).exit s with
      | none =>
        simp only; rw [hv, length_specLayers]
        split
        · rw [← specLayers_snoc c (min w m) (a + 1), show min w m + 1 = min (w + 1) m by omega]
          exact stampSlideEnv_eq_recoverEnv c w e he m (a + 1) _ _ _ _
            (stampWindow_init c w (a + 1) m _ _)
        · rw [show min w m = min (w + 1) m by omega]
          exact stampSlideEnv_eq_recoverEnv c w e he m (a + 1) _ _ _ _
            (stampWindow_init c w (a + 1) m _ _)
      | some _ =>
        exact stampSlideEnv_eq_recoverEnv c w e he m (a + 1) _ _ _ _
          (stampWindow_init c w (a + 1) m _ _)
    · simp only [hs, ↓reduceIte]
      exact stampSlideEnv_eq_recoverEnv c w e he m (a + 1) _ _ _ _
        (stampWindow_init c w (a + 1) m _ _)

/-- With no foreign writes, the loop under interference is the loop as written. -/
theorem recoverEnv_none (c : OpCfg Loc Val) :
    ∀ m a s, recoverEnv c (fun _ => none) a m s = recover c a m s
  | 0, _, _ => rfl
  | m + 1, a, s => by
    simp only [recoverEnv, recover, interfere]
    exact recoverEnv_none c m (a + 1) _

/-- Missed-bump mutant: a write moves the accumulator 0 → 4 before item 0 without bumping.
The fresh-looking window commits 1; the loop under the same write gives 5. -/
theorem stampSlideEnv_missed_bump_breaks :
    let old : State Nat Nat := fun l => if l = 0 then 0 else 1
    let now : State Nat Nat := fun l => if l = 0 then 4 else 1
    let e : Env Nat Nat := fun a => if a = 0 then some (fun _ => false, fun _ => now) else none
    ¬ CleanW e ∧ SInv (wCfg 1) 0 0 1 old 0 0 (specLayers (wCfg 1) 0 1 old) ∧
    stampSlideEnv (wCfg 1) 0 e 0 1 0 0 (specLayers (wCfg 1) 0 1 old) old 0 = 1 ∧
    recoverEnv (wCfg 1) e 0 1 old 0 = 5 := by
  intro old now e
  have quiet : (guardX (wCfg 1) 0).exit now = none :=
    (guardX_exit_none (wCfg 1) 0 now).2 (by
      funext l
      simp only [wCfg, wPre]
      split
      · subst_vars; simp [now]
      · rfl)
  have ie : ∀ v s, interfere e 0 v s = (v, now) := fun _ _ => by simp [interfere, e]
  refine ⟨fun h => absurd (congrFun (h 0 (fun _ => false) (fun _ => now) (by simp [e]) old rfl) 0)
      (by simp [old, now]),
    stampWindow_init (wCfg 1) 0 0 1 old 0, ?_, ?_⟩
  · simp only [stampSlideEnv, ie, ↓reduceIte, quiet, List.headD]
    simp [specLayers, view, bufRun, guardX, widenR, wCfg, wRest, old, now]
  · simp only [recoverEnv, ie, quiet]
    simp [guardX, widenR, wCfg, wRest, now]

/-- `CleanW` is strictly weaker: an unbumped no-op write satisfies it but not `AllBump`. -/
theorem cleanW_not_clean :
    let e : Env Nat Nat := fun _ => some (fun _ => false, id)
    CleanW e ∧ ¬ AllBump e :=
  ⟨fun _ _ _ h _ _ => by cases h; rfl, fun h => absurd (h 0 _ id rfl id) Bool.false_ne_true⟩

/-- The state-dependent flag earns its keep: clearing location 0 bumps only when it changes
something. That satisfies `CleanW`; the same write never bumping does not, nor always (`AllBump`). -/
theorem cleanW_state_flag :
    let f : State Nat Nat → State Nat Nat := fun s l => if l = 0 then 0 else s l
    let e : Env Nat Nat := fun _ => some (fun s => s 0 != 0, f)
    CleanW e ∧ ¬ AllBump e ∧ ¬ CleanW (fun _ => some (fun _ => false, f)) := by
  intro f e
  refine ⟨fun _ d g h s hd => ?_, fun h => ?_, fun h => ?_⟩
  · cases h
    funext l
    simp only [bne_eq_false_iff_eq] at hd
    by_cases hl : l = 0 <;> simp [f, hl, hd]
  · simpa using h 0 _ f rfl (fun _ => 0)
  · simpa [f] using congrFun (h 0 _ f rfl (fun _ => 1) rfl) 0
end PsyncLoop

/-- info: 'PsyncLoop.interfere_SInv' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in
#print axioms PsyncLoop.interfere_SInv
/-- info: 'PsyncLoop.stampSlideEnv_eq_recoverEnv' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in
#print axioms PsyncLoop.stampSlideEnv_eq_recoverEnv
/-- info: 'PsyncLoop.recoverEnv_none' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in
#print axioms PsyncLoop.recoverEnv_none
/-- info: 'PsyncLoop.stampSlideEnv_missed_bump_breaks' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in
#print axioms PsyncLoop.stampSlideEnv_missed_bump_breaks
/-- info: 'PsyncLoop.cleanW_not_clean' does not depend on any axioms -/
#guard_msgs in
#print axioms PsyncLoop.cleanW_not_clean
/-- info: 'PsyncLoop.cleanW_state_flag' depends on axioms: [propext, Quot.sound] -/
#guard_msgs in
#print axioms PsyncLoop.cleanW_state_flag
