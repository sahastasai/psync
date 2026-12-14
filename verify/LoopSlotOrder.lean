import LoopPoll

/-! Active storage order is irrelevant to the completion model. This is a
model-to-model simulation, not a translation of Rust's physical slot pool. -/
namespace LoopSlotOrder

open LoopSlots

variable {X Y : Type}

/-- Preserve result-index/input pairs, including their multiplicities. -/
structure Rel (s t : St X Y) : Prop where
  results : s.results = t.results
  active : s.active.Perm t.active

/-- A step can be replayed from any related ordering of the active entries. -/
theorem step_transport {xs : List X} {f : X → Y} {s t u : St X Y}
    (hr : Rel s t) (hs : Step xs f s u) :
    ∃ v, Step xs f t v ∧ Rel u v := by
  cases hs with
  | admit s x hx =>
    refine ⟨⟨t.results ++ [none], t.active ++ [(t.results.length, x)]⟩,
      Step.admit t x (hr.results ▸ hx), ?_⟩
    exact ⟨by simp [hr.results], by simpa [hr.results] using hr.active.append_right _⟩
  | complete results a b j x =>
    obtain ⟨tr, ta⟩ := t
    have hres : results = tr := hr.results
    have hact : (a ++ (j, x) :: b).Perm ta := hr.active
    subst hres
    have hm : (j, x) ∈ ta := hact.subset (by simp)
    obtain ⟨a', b', rfl⟩ := List.append_of_mem hm
    exact ⟨⟨results.set j (some (f x)), a' ++ b'⟩, Step.complete results a' b' j x,
      rfl, (List.perm_middle.symm.trans (hact.trans List.perm_middle)).cons_inv⟩

/-- Every finite abstract run has a run with the same result vector from a
permuted active list. No freshness assumption is needed for transport itself. -/
theorem steps_transport {xs : List X} {f : X → Y} {s t u : St X Y}
    (hr : Rel s t) (hs : Steps xs f s u) :
    ∃ v, Steps xs f t v ∧ Rel u v := by
  induction hs with
  | refl => exact ⟨t, Steps.refl t, hr⟩
  | tail _ h ih =>
    obtain ⟨v, hv, hrel⟩ := ih
    obtain ⟨w, hw, hwrel⟩ := step_transport hrel h
    exact ⟨w, Steps.tail hv hw, hwrel⟩

/-- A physical-order list may be swept while retaining any abstract ordering
as the initial state. The endpoint agrees up to permutation, not list equality. -/
theorem sweep_transport (xs : List X) (f : X → Y) (ready : Nat × X → Bool)
    (results : List (Option Y)) {physical abstract : List (Nat × X)}
    (hp : physical.Perm abstract) :
    ∃ v, Steps xs f ⟨results, abstract⟩ v ∧
      Rel (LoopPoll.pass f ready results [] physical) v := by
  exact steps_transport (s := ⟨results, physical⟩) (t := ⟨results, abstract⟩) ⟨rfl, hp⟩
    (by simpa using LoopPoll.pass_steps xs f ready physical [] results)

/-- What a step can do to the result vector. -/
theorem step_results {xs : List X} {f : X → Y} {s u : St X Y} (h : Step xs f s u) :
    (∃ x, xs[s.results.length]? = some x ∧ u.results = s.results ++ [none]) ∨
      ∃ j x, (j, x) ∈ s.active ∧ u.results = s.results.set j (some (f x)) := by
  cases h with
  | admit s x hx => exact .inl ⟨x, hx, rfl⟩
  | complete results a b j x => exact .inr ⟨j, x, by simp, rfl⟩

/-- Mutant relation: equal results, and the active index and input lists are
permutations separately. It relates these states, yet completing `(0, 1)` in the
first has no counterpart in the second. So the pairing in `Rel` is necessary. -/
theorem unpaired_mutant :
    let s : St Nat Nat := ⟨[none, none], [(0, 1), (1, 2)]⟩
    let t : St Nat Nat := ⟨[none, none], [(0, 2), (1, 1)]⟩
    (s.active.map Prod.fst).Perm (t.active.map Prod.fst) ∧
    (s.active.map Prod.snd).Perm (t.active.map Prod.snd) ∧
    ∃ u, Step [] id s u ∧ ∀ v, Step [] id t v → v.results ≠ u.results := by
  refine ⟨by decide, by decide, ⟨[some 1, none], [(1, 2)]⟩,
    Step.complete [none, none] [] [(1, 2)] 0 1, fun v hv => ?_⟩
  rcases step_results hv with ⟨x, hx, -⟩ | ⟨j, x, hm, hv⟩
  · simp at hx
  · simp at hm
    rcases hm with ⟨rfl, rfl⟩ | ⟨rfl, rfl⟩ <;> simp [hv]

/-- Storage indices cannot replace result indices: after reuse, they disagree. -/
theorem storage_index_mutant :
    ([some 11, none, none] : List (Option Nat)).set 2 (some 33) ≠
      [some 11, none, none].set 0 (some 33) := by decide

end LoopSlotOrder

#print axioms LoopSlotOrder.step_transport
#print axioms LoopSlotOrder.steps_transport
#print axioms LoopSlotOrder.sweep_transport
#print axioms LoopSlotOrder.storage_index_mutant
#print axioms LoopSlotOrder.step_results
#print axioms LoopSlotOrder.unpaired_mutant
