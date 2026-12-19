/- #1737 DRAFT (unchecked until elaborated): value refinement of the Aeneas b89ab1e translation of
the V1 sync replay (`rt::resume(p)` replaced by `match p {}`), appended to ReplaySync1737.lean.
Reference semantics: fold over the outcomes, pushing Ok values, stopping at the first Err. -/
namespace replay_sync1737
open Aeneas Aeneas.Std Result ControlFlow

/-- What `enc` puts in the item vector (its `Ok` payload). -/
def encItem : core.result.Result Std.U32 Std.U32 →
    core.result.Result ((Option (rt.ResultResidual Std.U32)) × Option Std.U32) Never
  | .Ok v => .Ok (none, some v)
  | .Err e => .Ok (some e, none)

theorem enc_eq (o : core.result.Result Std.U32 Std.U32) : enc o = ok (encItem o) := by
  cases o <;> rfl

/-- First-error prefix replay: status and the values pushed before the first error. -/
def replaySpec : List (core.result.Result Std.U32 Std.U32) → List Std.U32 →
    core.result.Result Unit Std.U32 × List Std.U32
  | [], acc => (.Ok (), acc)
  | .Ok v :: xs, acc => replaySpec xs (acc ++ [v])
  | .Err e :: _, acc => (.Err e, acc)

/-- Sequential `?` semantics on the same outcomes. -/
def seqSpec : List (core.result.Result Std.U32 Std.U32) → List Std.U32 →
    core.result.Result (List Std.U32) Std.U32
  | [], acc => .Ok acc
  | .Ok v :: xs, acc => seqSpec xs (acc ++ [v])
  | .Err e :: _, _ => .Err e

theorem replaySpec_seqSpec (xs acc) :
    seqSpec xs acc = match replaySpec xs acc with
      | (.Ok (), l) => .Ok l
      | (.Err e, _) => .Err e := by
  induction xs generalizing acc with
  | nil => rfl
  | cons x xs ih => cases x <;> simp [seqSpec, replaySpec, ih]

theorem replay_state_loop_spec (xs : List (core.result.Result Std.U32 Std.U32)) :
    ∀ (it : alloc.vec.into_iter.IntoIter _) (out : alloc.vec.Vec Std.U32),
    it.val = xs.map encItem → out.val.length + xs.length ≤ U32.max →
    ∃ out' : alloc.vec.Vec Std.U32,
      replay_state_loop it out = ok ((replaySpec xs out.val).1, out') ∧
      out'.val = (replaySpec xs out.val).2 := by
  induction xs with
  | nil =>
    intro it out hit _
    refine ⟨out, ?_, rfl⟩
    unfold replay_state_loop; rw [loop]
    simp [replay_state_loop.body, alloc.vec.into_iter.IteratorIntoIter.next, hit, replaySpec]
  | cons x xs ih =>
    intro it out hit hlen
    cases x with
    | Err e =>
      refine ⟨out, ?_, rfl⟩
      unfold replay_state_loop; rw [loop]
      simp [replay_state_loop.body, alloc.vec.into_iter.IteratorIntoIter.next, hit, encItem,
        replaySpec, rt.item_at, rt.exit_at,
        rt.ResultResidual.Insts.Replay_sync1737RtRethrowResultTupleE.rethrow,
        core.result.Result.Insts.CoreOpsTry.branch,
        core.result.Result.Insts.CoreOpsTry_traitFromResidualResult.from_residual]
      sorry
    | Ok v =>
      sorry

end replay_sync1737
