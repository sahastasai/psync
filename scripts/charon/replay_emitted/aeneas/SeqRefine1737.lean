/- #1737: the Aeneas `replay` and the reference `sequential` (plain `?` loop over a slice) return the
same value on the same outcomes. Appended after ReplayRefine1737.lean by aeneas-refine-check.sh. -/
namespace replay_sync1737
open Aeneas Aeneas.Std Result ControlFlow

/-- Forget the `Vec` wrapper of a returned vector. -/
def toList : core.result.Result (alloc.vec.Vec Std.U32) Std.U32 → core.result.Result (List Std.U32) Std.U32
  | .Ok v => .Ok v.val
  | .Err e => .Err e

theorem toList_inj : ∀ a b, toList a = toList b → a = b
  | .Ok v, .Ok w, h => by
    simp only [toList, core.result.Result.Ok.injEq] at h; rw [alloc.vec.Vec.ext v w h]
  | .Err e, .Err f, h => by simp only [toList, core.result.Result.Err.injEq] at h; rw [h]
  | .Ok _, .Err _, h => by cases h
  | .Err _, .Ok _, h => by cases h

/-! ### `replay` (the `?`-returning variant of `replay_state`) -/

theorem rloop_nil (it : alloc.vec.into_iter.IntoIter _) (out : alloc.vec.Vec Std.U32)
    (hit : it.val = ([] : List (core.result.Result ((Option (rt.ResultResidual Std.U32)) ×
      Option Std.U32) Never))) :
    replay_loop it out = ok (.Ok out) := by
  unfold replay_loop; rw [loop]; simp only [replay_loop.body]; rw [next_nil it hit]
  simp

theorem rloop_err (it : alloc.vec.into_iter.IntoIter _) (out : alloc.vec.Vec Std.U32) (e : Std.U32)
    (tl) (hit : it.val = encItem (.Err e) :: tl) :
    replay_loop it out = ok (.Err e) := by
  obtain ⟨it', hn, -⟩ := next_cons it _ tl hit
  unfold replay_loop; rw [loop]; simp only [replay_loop.body]; rw [hn]
  simp [encItem, rt.item_at, rt.exit_at,
    rt.ResultResidual.Insts.Replay_sync1737RtRethrowResultTupleE.rethrow,
    core.result.Result.Insts.CoreOpsTry.branch,
    core.result.Result.Insts.CoreOpsTry_traitFromResidualResult.from_residual]

theorem rloop_ok (it : alloc.vec.into_iter.IntoIter _) (out : alloc.vec.Vec Std.U32) (v : Std.U32)
    (tl) (hit : it.val = encItem (.Ok v) :: tl) (h : out.val.length + 1 ≤ U32.max) :
    ∃ it' out1, it'.val = tl ∧ out1.val = out.val ++ [v] ∧
      replay_loop it out = replay_loop it' out1 := by
  obtain ⟨it', hn, hv⟩ := next_cons it _ tl hit
  obtain ⟨out1, hp, hv1⟩ := push_ok out v h
  refine ⟨it', out1, hv, hv1, ?_⟩
  unfold replay_loop; rw [loop]; simp only [replay_loop.body]; rw [hn]
  simp [encItem, rt.item_at, rt.rest_at, core.option.Option.unwrap, hp]

theorem replay_loop_spec (xs : List (core.result.Result Std.U32 Std.U32)) :
    ∀ (it : alloc.vec.into_iter.IntoIter _) (out : alloc.vec.Vec Std.U32),
    it.val = xs.map encItem → out.val.length + xs.length ≤ U32.max →
    ∃ r, replay_loop it out = ok r ∧ toList r = seqSpec xs out.val := by
  induction xs with
  | nil => intro it out hit _; exact ⟨_, rloop_nil it out hit, rfl⟩
  | cons x xs ih =>
    intro it out hit hlen
    cases x with
    | Err e => exact ⟨_, rloop_err it out e _ hit, rfl⟩
    | Ok v =>
      simp only [List.length_cons] at hlen
      obtain ⟨it', out1, hv, hv1, heq⟩ := rloop_ok it out v _ hit (by omega)
      obtain ⟨r, h1, h2⟩ := ih it' out1 hv (by rw [hv1]; simp; omega)
      exact ⟨r, by rw [heq, h1], by rw [h2, hv1]; rfl⟩

/-! ### `sequential` over a slice iterator: the remaining items are `slice.val.drop i` -/

theorem snext_nil {T : Type} (it : core.slice.iter.Iter T) (h : it.slice.val.drop it.i = []) :
    core.slice.iter.IteratorSliceIter.next it = ok (none, it) := by
  rw [List.drop_eq_nil_iff] at h
  unfold core.slice.iter.IteratorSliceIter.next
  rw [dif_neg (by simp [Slice.len_val]; omega)]

theorem snext_cons {T : Type} (it : core.slice.iter.Iter T) (hd : T) (tl : List T)
    (h : it.slice.val.drop it.i = hd :: tl) :
    ∃ it' : core.slice.iter.Iter T,
      core.slice.iter.IteratorSliceIter.next it = ok (some hd, it') ∧ it'.slice.val.drop it'.i = tl := by
  have hlt : it.i < it.slice.val.length := by
    apply Nat.lt_of_not_le; intro hle; rw [List.drop_eq_nil_iff.mpr hle] at h; cases h
  rw [List.drop_eq_getElem_cons hlt] at h; injection h with h1 h2
  unfold core.slice.iter.IteratorSliceIter.next
  rw [dif_pos (by simp [Slice.len_val]; omega)]
  refine ⟨{ it with i := it.i + 1 }, ?_, h2⟩
  rw [← h1]; first | rfl | simp [Slice.getElem_Nat_eq]

theorem sloop_nil (it : core.slice.iter.Iter (core.result.Result Std.U32 Std.U32))
    (out : alloc.vec.Vec Std.U32) (h : it.slice.val.drop it.i = []) :
    sequential_loop it out = ok (.Ok out) := by
  unfold sequential_loop; rw [loop]; simp only [sequential_loop.body]; rw [snext_nil it h]
  simp

theorem sloop_err (it : core.slice.iter.Iter (core.result.Result Std.U32 Std.U32))
    (out : alloc.vec.Vec Std.U32) (e : Std.U32) (tl) (h : it.slice.val.drop it.i = .Err e :: tl) :
    sequential_loop it out = ok (.Err e) := by
  obtain ⟨it', hn, -⟩ := snext_cons it _ tl h
  unfold sequential_loop; rw [loop]; simp only [sequential_loop.body]; rw [hn]
  simp [core.result.Result.Insts.CoreOpsTry.branch,
    core.result.Result.Insts.CoreOpsTry_traitFromResidualResult.from_residual]

theorem sloop_ok (it : core.slice.iter.Iter (core.result.Result Std.U32 Std.U32))
    (out : alloc.vec.Vec Std.U32) (v : Std.U32) (tl) (h : it.slice.val.drop it.i = .Ok v :: tl)
    (hl : out.val.length + 1 ≤ U32.max) :
    ∃ it' out1, it'.slice.val.drop it'.i = tl ∧ out1.val = out.val ++ [v] ∧
      sequential_loop it out = sequential_loop it' out1 := by
  obtain ⟨it', hn, hv⟩ := snext_cons it _ tl h
  obtain ⟨out1, hp, hv1⟩ := push_ok out v hl
  refine ⟨it', out1, hv, hv1, ?_⟩
  unfold sequential_loop; rw [loop]; simp only [sequential_loop.body]; rw [hn]
  simp [core.result.Result.Insts.CoreOpsTry.branch, hp]

theorem sequential_loop_spec (xs : List (core.result.Result Std.U32 Std.U32)) :
    ∀ (it : core.slice.iter.Iter _) (out : alloc.vec.Vec Std.U32),
    it.slice.val.drop it.i = xs → out.val.length + xs.length ≤ U32.max →
    ∃ r, sequential_loop it out = ok r ∧ toList r = seqSpec xs out.val := by
  induction xs with
  | nil => intro it out hit _; exact ⟨_, sloop_nil it out hit, rfl⟩
  | cons x xs ih =>
    intro it out hit hlen
    cases x with
    | Err e => exact ⟨_, sloop_err it out e _ hit, rfl⟩
    | Ok v =>
      simp only [List.length_cons] at hlen
      obtain ⟨it', out1, hv, hv1, heq⟩ := sloop_ok it out v _ hit (by omega)
      obtain ⟨r, h1, h2⟩ := ih it' out1 hv (by rw [hv1]; simp; omega)
      exact ⟨r, by rw [heq, h1], by rw [h2, hv1]; rfl⟩

/-- Refinement: on the same outcomes `os` (the replay receives them encoded by `enc`), the Aeneas
`replay` and `sequential` both succeed with the same value, namely the `?` fold `seqSpec`. -/
theorem replay_refines_sequential (os : List (core.result.Result Std.U32 Std.U32))
    (items : alloc.vec.Vec _) (s : Slice (core.result.Result Std.U32 Std.U32))
    (out : alloc.vec.Vec Std.U32) (hi : items.val = os.map encItem) (hs : s.val = os)
    (hlen : out.val.length + os.length ≤ U32.max) :
    ∃ r, replay items out = ok r ∧ sequential s out = ok r ∧ toList r = seqSpec os out.val := by
  obtain ⟨r1, h1, e1⟩ := replay_loop_spec os items out hi hlen
  obtain ⟨r2, h2, e2⟩ := sequential_loop_spec os ⟨s, 0⟩ out (by simp [hs]) hlen
  have : r1 = r2 := toList_inj _ _ (by rw [e1, e2])
  subst this
  refine ⟨r1, ?_, ?_, e1⟩
  · unfold replay alloc.vec.IntoIteratorVec.into_iter
    first
    | exact (bind_tc_ok (α := alloc.vec.into_iter.IntoIter _) items (fun iter => replay_loop iter out)).trans h1
    | simp [h1]
  · unfold sequential SharedSlice.Insts.CoreIterTraitsCollectIntoIteratorSharedIter.into_iter
    first
    | exact (bind_tc_ok (α := core.slice.iter.Iter _) ⟨s, 0⟩ (fun iter => sequential_loop iter out)).trans h2
    | simp [h2]

end replay_sync1737
