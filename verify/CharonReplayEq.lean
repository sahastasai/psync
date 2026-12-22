import CharonReplay

/-!
# `replay` from Charon runs the rests in slot order

`CharonReplay.body1` is the LLBC of `replay` (`scripts/charon/replay/src/lib.rs`), unedited.
If every slot is `Ok`, running it leaves `*s` as the in-order fold of `rest` over the slot values,
`*err` untouched and returns 0; the first `Err` slot stops the replay and is rethrown.
`rest` is the placeholder `*s += v` (`Int`, so `wrapping_add` is not modelled): this is the fold
`LoopReplay.replay_eq` assumes, not yet its `Overlay` form (that needs a `rest` that overwrites
its write set with the slot value).
-/

namespace PsyncCharon.Replay
open PsyncFootprint

set_option maxHeartbeats 8000000 in
/-- $$\forall k,\ ok_k \ne 0 \implies s' = \mathrm{foldl}\,(+)\,s\,[val_0, val_1, val_2],\ err' = err,\ ret = 0$$ -/
theorem replay_all_ok (m : Mem) (h0 : m (1, [0]) ≠ 0) (h1 : m (1, [1]) ≠ 0) (h2 : m (1, [2]) ≠ 0) :
    exec prog.body 100 body1 m (3, []) = [m (2, [0]), m (2, [1]), m (2, [2])].foldl (· + ·) (m (3, [])) ∧
    exec prog.body 100 body1 m (4, []) = m (4, []) ∧ exec prog.body 100 body1 m (0, []) = 0 := by
  simp [exec, body1, body0, prog, Program.body, Stmt.subst, Op.subst, subst, Op.eval, h0, h1, h2]

set_option maxHeartbeats 8000000 in
/-- $$ok_0 \ne 0,\ ok_1 = 0 \implies s' = s + val_0,\ err' = val_1,\ ret = 1$$ -/
theorem replay_err1 (m : Mem) (h0 : m (1, [0]) ≠ 0) (h1 : m (1, [1]) = 0) :
    exec prog.body 100 body1 m (3, []) = m (3, []) + m (2, [0]) ∧
    exec prog.body 100 body1 m (4, []) = m (2, [1]) ∧ exec prog.body 100 body1 m (0, []) = 1 := by
  simp [exec, body1, body0, prog, Program.body, Stmt.subst, Op.subst, subst, Op.eval, h0, h1]

/-- `body1` with `rest`'s `s` argument redirected to `val[1]`: the rest writes what the next
iteration reads. -/
def redirect : Stmt → Stmt
  | .seq a b => .seq (redirect a) (redirect b)
  | .ite c t e => .ite c (redirect t) (redirect e)
  | .while c b => .while c (redirect b)
  | .call f σ => .call f (fun k => if k = 1 then (2, [1]) else σ k)
  | s => s

/-! ## Mutant: a rest that writes the next slot's value breaks the fold -/
theorem mutant_breaks_fold :
    exec prog.body 100 (redirect body1) (fun _ => 1) (3, []) ≠
      [1, 1, 1].foldl (· + ·) (1 : Int) := by
  decide

end PsyncCharon.Replay

#print axioms PsyncCharon.Replay.replay_all_ok
#print axioms PsyncCharon.Replay.replay_err1
#print axioms PsyncCharon.Replay.mutant_breaks_fold
