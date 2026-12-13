import CharonReplayOw

/-!
# `replay_ow` from Charon overwrites each slot's own place

`CharonReplayOw.body1` is the LLBC of `replay` (`scripts/charon/replay_ow/src/lib.rs`), unedited.
`put` overwrites its write set `{s_k}` with `val[k]`, so the three iterations write disjoint
places: if every slot is `Ok`, `s_k' = val_k`, `*err` is untouched and the result is 0. The first
`Err` slot stops the replay before any later `put`. Places: `ok` 1, `val` 2, `s_k` 3+k, `err` 6.
`Int`, not `u32`. Instantiating `LoopReplay.replay_eq` is the next step.
-/

namespace PsyncCharon.Replay_ow
open PsyncFootprint

set_option maxRecDepth 8000 in
set_option maxHeartbeats 8000000 in
/-- $$\forall k,\ ok_k \ne 0 \implies s_k' = val_k,\ err' = err,\ ret = 0$$ -/
theorem replay_all_ok (m : Mem) (h0 : m (1, [0]) ≠ 0) (h1 : m (1, [1]) ≠ 0) (h2 : m (1, [2]) ≠ 0) :
    exec prog.body 100 body1 m (3, []) = m (2, [0]) ∧ exec prog.body 100 body1 m (4, []) = m (2, [1]) ∧
    exec prog.body 100 body1 m (5, []) = m (2, [2]) ∧ exec prog.body 100 body1 m (6, []) = m (6, []) ∧
    exec prog.body 100 body1 m (0, []) = 0 := by
  simp [exec, body1, body0, prog, Program.body, Stmt.subst, Op.subst, subst, Op.eval, h0, h1, h2]

set_option maxHeartbeats 8000000 in
/-- $$ok_0 \ne 0,\ ok_1 = 0 \implies s_0' = val_0,\ s_1' = s_1,\ s_2' = s_2,\ err' = val_1,\ ret = 1$$ -/
theorem replay_err1 (m : Mem) (h0 : m (1, [0]) ≠ 0) (h1 : m (1, [1]) = 0) :
    exec prog.body 100 body1 m (3, []) = m (2, [0]) ∧ exec prog.body 100 body1 m (4, []) = m (4, []) ∧
    exec prog.body 100 body1 m (5, []) = m (5, []) ∧ exec prog.body 100 body1 m (6, []) = m (2, [1]) ∧
    exec prog.body 100 body1 m (0, []) = 1 := by
  simp [exec, body1, body0, prog, Program.body, Stmt.subst, Op.subst, subst, Op.eval, h0, h1]

set_option maxHeartbeats 8000000 in
/-- $$ok_0 = 0 \implies s_k' = s_k,\ err' = val_0,\ ret = 1$$ -/
theorem replay_err0 (m : Mem) (h0 : m (1, [0]) = 0) :
    exec prog.body 100 body1 m (3, []) = m (3, []) ∧ exec prog.body 100 body1 m (4, []) = m (4, []) ∧
    exec prog.body 100 body1 m (5, []) = m (5, []) ∧ exec prog.body 100 body1 m (6, []) = m (2, [0]) ∧
    exec prog.body 100 body1 m (0, []) = 1 := by
  simp [exec, body1, body0, prog, Program.body, Stmt.subst, Op.subst, subst, Op.eval, h0]

set_option maxRecDepth 8000 in
set_option maxHeartbeats 8000000 in
/-- $$ok_0, ok_1 \ne 0,\ ok_2 = 0 \implies s_0' = val_0,\ s_1' = val_1,\ s_2' = s_2,\ err' = val_2,\ ret = 1$$ -/
theorem replay_err2 (m : Mem) (h0 : m (1, [0]) ≠ 0) (h1 : m (1, [1]) ≠ 0) (h2 : m (1, [2]) = 0) :
    exec prog.body 100 body1 m (3, []) = m (2, [0]) ∧ exec prog.body 100 body1 m (4, []) = m (2, [1]) ∧
    exec prog.body 100 body1 m (5, []) = m (5, []) ∧ exec prog.body 100 body1 m (6, []) = m (2, [2]) ∧
    exec prog.body 100 body1 m (0, []) = 1 := by
  simp [exec, body1, body0, prog, Program.body, Stmt.subst, Op.subst, subst, Op.eval, h0, h1, h2]

/-- `body1` with every `put` aimed at `s_0`: the write sets overlap (write-write conflict). -/
def allOnS0 : Stmt → Stmt
  | .seq a b => .seq (allOnS0 a) (allOnS0 b)
  | .ite c t e => .ite c (allOnS0 t) (allOnS0 e)
  | .while c b => .while c (allOnS0 b)
  | .call f σ => .call f (fun k => if k = 1 then (3, []) else σ k)
  | s => s

/-- Slots all `Ok` with values 7, 8, 9; everything else 1. -/
def m0 : Mem := fun p => if p = (2, [0]) then 7 else if p = (2, [1]) then 8 else if p = (2, [2]) then 9 else 1

/-! ## Mutant: overlapping write sets lose slot 0's value (`s_0' = 9 ≠ 7 = val_0`) -/
theorem mutant_loses_slot0 : exec prog.body 100 (allOnS0 body1) m0 (3, []) ≠ m0 (2, [0]) := by
  decide +kernel

end PsyncCharon.Replay_ow

#print axioms PsyncCharon.Replay_ow.prog_valid
#print axioms PsyncCharon.Replay_ow.replay_all_ok
#print axioms PsyncCharon.Replay_ow.replay_err1
#print axioms PsyncCharon.Replay_ow.mutant_loses_slot0
