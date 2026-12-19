/- #1737 (checked: aeneas-refine-check.sh, trs j261219174727423-3743347-0 rc 0, no sorry): value refinement of the Aeneas b89ab1e translation of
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

theorem next_nil {T : Type} (it : alloc.vec.into_iter.IntoIter T) (h : it.val = []) :
    alloc.vec.into_iter.IteratorIntoIter.next it = ok (none, it) := by
  unfold alloc.vec.into_iter.IteratorIntoIter.next; split <;> simp_all

theorem next_cons {T : Type} (it : alloc.vec.into_iter.IntoIter T) (hd : T) (tl : List T)
    (h : it.val = hd :: tl) :
    ∃ it' : alloc.vec.into_iter.IntoIter T,
      alloc.vec.into_iter.IteratorIntoIter.next it = ok (some hd, it') ∧ it'.val = tl := by
  unfold alloc.vec.into_iter.IteratorIntoIter.next; split
  · simp_all
  · rename_i hd' tl' h'; rw [h] at h'; cases h'
    exact ⟨_, rfl, by first | simp | (unfold alloc.vec.Vec.from; rfl) | simp [alloc.vec.Vec.from]⟩

theorem push_ok (out : alloc.vec.Vec Std.U32) (v : Std.U32) (h : out.val.length + 1 ≤ U32.max) :
    ∃ out1 : alloc.vec.Vec Std.U32, out.push v = ok out1 ∧ out1.val = out.val ++ [v] := by
  unfold alloc.vec.Vec.push; simp [h]

theorem loop_nil (it : alloc.vec.into_iter.IntoIter _) (out : alloc.vec.Vec Std.U32)
    (hit : it.val = ([] : List (core.result.Result ((Option (rt.ResultResidual Std.U32)) ×
      Option Std.U32) Never))) :
    replay_state_loop it out = ok (.Ok (), out) := by
  unfold replay_state_loop; rw [loop]; simp only [replay_state_loop.body]; rw [next_nil it hit]
  simp

theorem loop_err (it : alloc.vec.into_iter.IntoIter _) (out : alloc.vec.Vec Std.U32) (e : Std.U32)
    (tl) (hit : it.val = encItem (.Err e) :: tl) :
    replay_state_loop it out = ok (.Err e, out) := by
  obtain ⟨it', hn, -⟩ := next_cons it _ tl hit
  unfold replay_state_loop; rw [loop]; simp only [replay_state_loop.body]; rw [hn]
  simp [encItem, rt.item_at, rt.exit_at,
    rt.ResultResidual.Insts.Replay_sync1737RtRethrowResultTupleE.rethrow,
    core.result.Result.Insts.CoreOpsTry.branch,
    core.result.Result.Insts.CoreOpsTry_traitFromResidualResult.from_residual]

theorem loop_ok (it : alloc.vec.into_iter.IntoIter _) (out : alloc.vec.Vec Std.U32) (v : Std.U32)
    (tl) (hit : it.val = encItem (.Ok v) :: tl) (h : out.val.length + 1 ≤ U32.max) :
    ∃ it' out1, it'.val = tl ∧ out1.val = out.val ++ [v] ∧
      replay_state_loop it out = replay_state_loop it' out1 := by
  obtain ⟨it', hn, hv⟩ := next_cons it _ tl hit
  obtain ⟨out1, hp, hv1⟩ := push_ok out v h
  refine ⟨it', out1, hv, hv1, ?_⟩
  unfold replay_state_loop; rw [loop]; simp only [replay_state_loop.body]; rw [hn]
  simp [encItem, rt.item_at, rt.rest_at, core.option.Option.unwrap, hp]

theorem replay_state_loop_spec (xs : List (core.result.Result Std.U32 Std.U32)) :
    ∀ (it : alloc.vec.into_iter.IntoIter _) (out : alloc.vec.Vec Std.U32),
    it.val = xs.map encItem → out.val.length + xs.length ≤ U32.max →
    ∃ out' : alloc.vec.Vec Std.U32,
      replay_state_loop it out = ok ((replaySpec xs out.val).1, out') ∧
      out'.val = (replaySpec xs out.val).2 := by
  induction xs with
  | nil => intro it out hit _; exact ⟨out, by rw [loop_nil it out hit]; rfl, rfl⟩
  | cons x xs ih =>
    intro it out hit hlen
    cases x with
    | Err e => exact ⟨out, by rw [loop_err it out e _ hit]; rfl, rfl⟩
    | Ok v =>
      simp only [List.length_cons] at hlen
      obtain ⟨it', out1, hv, hv1, heq⟩ := loop_ok it out v _ hit (by omega)
      obtain ⟨out', h1, h2⟩ := ih it' out1 hv (by rw [hv1]; simp; omega)
      exact ⟨out', by rw [heq, h1, hv1]; rfl, by rw [h2, hv1]; rfl⟩

end replay_sync1737
