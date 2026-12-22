import LoopGuard
import LoopMutant

/-!
# Discard and recovery after a fired guard exit (P3)

`guardX_silent_correct` covers runs in which no exit fires; `seqX` stops at the first exit with the
rest already run on a stale prefetch. Here the fired exit is the slow path: the speculative output
is discarded, and the item is re-run as written (prefix, then rest) on the state before it.

* `recover_correct`: from any state, with no `Fresh` or independence premise, the recovering run
  equals the loop as written.
* `recover_silent`: when no exit fires it is the guarded run of `guardX_silent_correct`.
* `keep_breaks` (mutant): keeping the speculative output on a fired exit gives a different state.
* `recover_needs_bound`: past `c.n` the two differ, so `k ≤ c.n` is needed.

Re-running on the pre-item state needs that state; `LoopBuffer.lean` holds the rest's writes in a
buffer until the exit is known, so nothing has to be saved.
-/

namespace PsyncLoop
open Psync

variable {Loc Val : Type}

/-- Items `a, …, a+m-1`: guarded rest if the exit is silent, else discard and re-run the item. -/
noncomputable def recover (c : OpCfg Loc Val) : Nat → Nat → State Loc Val → State Loc Val
  | _, 0, s => s
  | a, m + 1, s => recover c (a + 1) m <|
    match (guardX c a).exit s with
    | none => (guardX c a).op.run s
    | some _ => (c.r a).run ((c.p a).run s)

theorem recover_step (c : OpCfg Loc Val) (a : Nat) (ha : a < c.n) (s : State Loc Val) :
    (match (guardX c a).exit s with
      | none => (guardX c a).op.run s
      | some _ => (c.r a).run ((c.p a).run s)) = opSpec c a s := by
  rw [opSpec, if_pos ha]
  cases he : (guardX c a).exit s with
  | none => show (c.r a).run s = _; rw [(guardX_exit_none c a s).1 he]
  | some _ => rfl

/-- $$a + m \le n \implies \mathrm{recover}(a, m, \mathrm{run}(a, s_0)) = \mathrm{run}(a+m, s_0)$$ -/
theorem recover_run (c : OpCfg Loc Val) (s0 : State Loc Val) :
    ∀ m a, a + m ≤ c.n → recover c a m (run (opSpec c) a s0) = run (opSpec c) (a + m) s0
  | 0, _, _ => rfl
  | m + 1, a, hk => by
    simp only [recover]
    rw [recover_step c a (by omega)]
    show recover c (a + 1) m (run (opSpec c) (a + 1) s0) = _
    rw [recover_run c s0 m (a + 1) (by omega)]; congr 1; omega

/-- **Recovery is correct from any state**: no `Fresh`, no independence premise. -/
theorem recover_correct (c : OpCfg Loc Val) (k : Nat) (hk : k ≤ c.n) (s : State Loc Val) :
    recover c 0 k s = run (opSpec c) k s := by
  simpa using recover_run c s k 0 (by omega)

/-- With no fired exit the recovering run is the guarded `seqX` run. -/
theorem recover_silent (c : OpCfg Loc Val) (k : Nat) (hk : k ≤ c.n) (s : State Loc Val)
    (h : (seqX (guardList c 0 k) s).2 = none) :
    recover c 0 k s = (seqX (guardList c 0 k) s).1 := by
  rw [recover_correct c k hk, guardX_silent_correct c k s hk h]

/-- Mutant: on `wCfg 1` from an unprefetched state the exit fires; recovery gives the loop's
accumulator 5, while keeping the speculative output (plain `seqX`) leaves 0. -/
theorem keep_breaks :
    let s0 : State Nat Nat := fun l => if l = 1 then 5 else 0
    (seqX (guardList (wCfg 1) 0 1) s0).2 = some 0 ∧
    recover (wCfg 1) 0 1 s0 0 = 5 ∧ (seqX (guardList (wCfg 1) 0 1) s0).1 0 = 0 ∧
    recover (wCfg 1) 0 1 s0 0 ≠ (seqX (guardList (wCfg 1) 0 1) s0).1 0 := by
  intro s0
  refine pins_ne' ?_ (by decide)
  have hne : (wPre 0).run s0 ≠ s0 := by
    intro e; have := congrFun e 2; simp [wPre, s0] at this
  have hx : (guardX (wCfg 1) 0).exit s0 = some 0 := by
    cases he : (guardX (wCfg 1) 0).exit s0 with
    | none => exact absurd ((guardX_exit_none (wCfg 1) 0 s0).1 he) hne
    | some e => simp only [guardX] at he; split at he <;> simp_all
  refine ⟨by simp [guardList, seqX, hx], ?_, ?_⟩
  · rw [recover_correct (wCfg 1) 1 (Nat.le_refl _)]
    simp [run, opSpec, wCfg, wPre, wRest, s0]
  · simp only [guardList, seqX, hx]; simp [guardX, widenR, wCfg, wRest, s0]

/-- `recover_correct` needs `k ≤ c.n`. `recover` re-runs `p a`, `r a` at every `a`, but `opSpec` is
the identity past `c.n`. With `wCfg 0` (no items) and input 5, one step of `recover` copies it into
the slot and adds it to the accumulator (5); the loop as written leaves it at 0. -/
theorem recover_needs_bound :
    let s0 : State Nat Nat := fun l => if l = 1 then 5 else 0
    recover (wCfg 0) 0 1 s0 0 = 5 ∧ run (opSpec (wCfg 0)) 1 s0 0 = 0 := by
  intro s0
  have hne : (wPre 0).run s0 ≠ s0 := by
    intro e; have := congrFun e 2; simp [wPre, s0] at this
  have hx : (guardX (wCfg 0) 0).exit s0 = some 0 := by
    cases he : (guardX (wCfg 0) 0).exit s0 with
    | none => exact absurd ((guardX_exit_none (wCfg 0) 0 s0).1 he) hne
    | some e => simp only [guardX] at he; split at he <;> simp_all
  refine ⟨?_, by simp [run, opSpec, wCfg, s0]⟩
  simp only [recover, hx]; simp [wCfg, wPre, wRest, s0]

end PsyncLoop

#print axioms PsyncLoop.recover_correct
#print axioms PsyncLoop.recover_silent
#print axioms PsyncLoop.keep_breaks
#print axioms PsyncLoop.recover_needs_bound
