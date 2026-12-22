/-!
# LoopSlots: the slot-index invariant of `join_all_bounded` (model lemma)

`JoinAllBounded::poll` (`src/graph_rt.rs`) runs the prefixes of a `for` loop's items with at
most `bound` in flight. **Admission** takes the next item from the iterator, pushes
`(results.len(), future)` to `active` and pushes a `None` slot to `results`. **Completion** of any
active future, in any order, writes `results[index] = Some(output)` and removes the future from
`active`. When `active` is empty and the iterator is exhausted, the final vector is `results`
read in slot order.

This file models that bookkeeping and proves that the final vector equals the inputs mapped in
input order (`final_eq_map`), whatever the order of completions. It follows that the macro's
in-order replay sees the same earliest error as the sequential loop (`final_mapM`).

**Scope.** This is a *model* lemma. The model was written by hand from `src/graph_rt.rs`;
nothing connects it mechanically to the Rust (the translation boundary, `gen_ok`/P5, stays
OPEN). Left out: panics (they stop admission; the macro rethrows them), the token accounting
(it limits *when* admission happens, not *which slot* an item gets), and wakers. An item's
output is `f x`, so prefixes are modelled as pure, total functions of their input.
-/

namespace LoopSlots

variable {X Y : Type}

/-- The bookkeeping of `JoinAllBounded`: one slot per admitted item, and the in-flight futures,
each carrying the slot index it was admitted with and (standing in for the future) its input. -/
structure St (X Y : Type) where
  results : List (Option Y)
  active : List (Nat × X)

/-- The starting state: nothing admitted. -/
def St.init {X Y : Type} : St X Y := ⟨[], []⟩

/-- One step of `poll`. `admit`: the iterator yields the next input `x = xs[results.len()]`, which
gets slot `results.len()`. `complete`: any active future finishes and writes its own slot. -/
inductive Step {X Y : Type} (xs : List X) (f : X → Y) : St X Y → St X Y → Prop
  | admit (s : St X Y) (x : X) (hx : xs[s.results.length]? = some x) :
      Step xs f s ⟨s.results ++ [none], s.active ++ [(s.results.length, x)]⟩
  | complete (results : List (Option Y)) (a b : List (Nat × X)) (j : Nat) (x : X) :
      Step xs f ⟨results, a ++ (j, x) :: b⟩ ⟨results.set j (some (f x)), a ++ b⟩

/-- Any number of steps. -/
inductive Steps {X Y : Type} (xs : List X) (f : X → Y) : St X Y → St X Y → Prop
  | refl (s : St X Y) : Steps xs f s s
  | tail {s t u : St X Y} : Steps xs f s t → Step xs f t u → Steps xs f s u

/-- The invariant: "the slot index carried by a future is its input's index". -/
structure Inv {X Y : Type} (xs : List X) (f : X → Y) (s : St X Y) : Prop where
  /-- An active future for slot `j` runs input `xs[j]`, and slot `j` is still empty. -/
  active_ok : ∀ (j : Nat) (x : X), (j, x) ∈ s.active → xs[j]? = some x ∧ s.results[j]? = some none
  /-- A filled slot `j` holds the output for input `xs[j]`. -/
  filled_ok : ∀ (j : Nat) (y : Y), s.results[j]? = some (some y) → ∃ x : X, xs[j]? = some x ∧ y = f x
  /-- An empty slot has a future in flight. -/
  empty_active : ∀ j : Nat, s.results[j]? = some none → ∃ x : X, (j, x) ∈ s.active
  /-- No two futures share a slot. -/
  distinct : s.active.Pairwise (fun p q => p.1 ≠ q.1)

theorem inv_init (xs : List X) (f : X → Y) : Inv xs f St.init where
  active_ok := by simp [St.init]
  filled_ok := by simp [St.init]
  empty_active := by simp [St.init]
  distinct := by simp [St.init]

/-- `l[j]? = some v` puts `j` inside the list. -/
private theorem lt_of_getElem?_eq_some {α} {l : List α} {j : Nat} {v : α}
    (h : l[j]? = some v) : j < l.length := by
  rcases Nat.lt_or_ge j l.length with hj | hj
  · exact hj
  · simp [List.getElem?_eq_none hj] at h

/-- Slot lookups after admission: old slots unchanged, the new slot empty, nothing beyond. -/
private theorem get_push (r : List (Option Y)) (j : Nat) :
    (r ++ [none])[j]? = if j < r.length then r[j]? else if j = r.length then some none
      else none := by
  rw [List.getElem?_append]
  split
  · rfl
  · split
    · subst_vars; simp
    · rename_i h1 h2
      have : j - r.length ≠ 0 := by omega
      simp [this]

theorem inv_step {xs : List X} {f : X → Y} {s t : St X Y}
    (hi : Inv xs f s) (hs : Step xs f s t) : Inv xs f t := by
  cases hs with
  | admit s x hx =>
    constructor
    · intro j x' hm
      simp only [List.mem_append, List.mem_singleton, Prod.mk.injEq] at hm
      rw [get_push]
      rcases hm with hm | ⟨rfl, rfl⟩
      · have ⟨h1, h2⟩ := hi.active_ok j x' hm
        exact ⟨h1, by rw [if_pos (lt_of_getElem?_eq_some h2)]; exact h2⟩
      · exact ⟨hx, by simp⟩
    · intro j y h
      rw [get_push] at h
      split at h
      · exact hi.filled_ok j y h
      · split at h <;> simp at h
    · intro j h
      rw [get_push] at h
      split at h
      · have ⟨x', hm⟩ := hi.empty_active j h
        exact ⟨x', List.mem_append_left _ hm⟩
      · split at h
        · subst_vars; exact ⟨x, by simp⟩
        · simp at h
    · rw [List.pairwise_append]
      refine ⟨hi.distinct, by simp, ?_⟩
      intro p hp q hq
      simp only [List.mem_singleton] at hq
      subst hq
      have := lt_of_getElem?_eq_some (hi.active_ok p.1 p.2 hp).2
      simp only; omega
  | complete results a b j x =>
    have hmem : (j, x) ∈ a ++ (j, x) :: b := by simp
    have ⟨hxj, hrj⟩ := hi.active_ok j x hmem
    have hjlt := lt_of_getElem?_eq_some hrj
    have hd := hi.distinct
    rw [List.pairwise_append, List.pairwise_cons] at hd
    obtain ⟨hda, ⟨hdj, hdb⟩, hdab⟩ := hd
    -- every other active future has a different slot
    have hne : ∀ j' x', (j', x') ∈ a ++ b → j' ≠ j := by
      intro j' x' hm
      rcases List.mem_append.mp hm with hm | hm
      · exact hdab (j', x') hm (j, x) (by simp)
      · exact fun h => hdj (j', x') hm h.symm
    have hset : ∀ j', (results.set j (some (f x)))[j']? =
        if j = j' then some (some (f x)) else results[j']? := by
      intro j'
      rw [List.getElem?_set]
      split <;> simp_all
    constructor
    · intro j' x' hm
      have h1 := hi.active_ok j' x'
        (by rcases List.mem_append.mp hm with h | h <;> simp [h])
      have := hne j' x' hm
      rw [hset, if_neg (Ne.symm this)]
      exact h1
    · intro j' y h
      rw [hset] at h
      split at h
      · subst_vars; simp at h; exact ⟨x, hxj, h.symm⟩
      · exact hi.filled_ok j' y h
    · intro j' h
      rw [hset] at h
      split at h
      · simp at h
      · rename_i hjj
        have ⟨x', hm⟩ := hi.empty_active j' h
        refine ⟨x', ?_⟩
        rcases List.mem_append.mp hm with hm | hm
        · exact List.mem_append_left _ hm
        · rcases List.mem_cons.mp hm with hm | hm
          · simp at hm; exact absurd hm.1.symm hjj
          · exact List.mem_append_right _ hm
    · exact List.pairwise_append.mpr ⟨hda, hdb, fun p hp q hq => hdab p hp q (by simp [hq])⟩

theorem inv_steps {xs : List X} {f : X → Y} {s t : St X Y}
    (hi : Inv xs f s) (hs : Steps xs f s t) : Inv xs f t := by
  induction hs with
  | refl => exact hi
  | tail _ h ih => exact inv_step ih h

/-- **Final vector in input order.** Once every input is admitted and nothing is in flight, the
slots read in order are the outputs in input order, whatever order the futures completed in. -/
theorem final_eq_map {xs : List X} {f : X → Y} {s : St X Y} (hi : Inv xs f s)
    (hlen : s.results.length = xs.length) (hidle : s.active = []) :
    s.results = xs.map (fun x => some (f x)) := by
  apply List.ext_getElem?
  intro j
  rw [List.getElem?_map]
  rcases Nat.lt_or_ge j s.results.length with hj | hj
  · have hsome : s.results[j]? = some s.results[j] := List.getElem?_eq_getElem hj
    cases hv : s.results[j] with
    | none =>
      rw [hv] at hsome
      have ⟨x, hm⟩ := hi.empty_active j hsome
      simp [hidle] at hm
    | some y =>
      rw [hv] at hsome
      have ⟨x, hx, hy⟩ := hi.filled_ok j y hsome
      simp [hsome, hx, hy]
  · rw [List.getElem?_eq_none hj, List.getElem?_eq_none (by omega)]
    rfl

/-- From the start, any run of `poll` that ends with every input admitted and nothing in
flight yields the outputs in input order. -/
theorem run_final {xs : List X} {f : X → Y} {t : St X Y} (hs : Steps xs f St.init t)
    (hlen : t.results.length = xs.length) (hidle : t.active = []) :
    t.results = xs.map (fun x => some (f x)) :=
  final_eq_map (inv_steps (inv_init xs f) hs) hlen hidle

private theorem filterMap_some_map {Z : Type} (g : X → Z) (xs : List X) :
    (xs.map (fun x => some (g x))).filterMap id = xs.map g := by
  induction xs with
  | nil => rfl
  | cons x xs ih => simp only [List.map_cons, List.filterMap_cons, id, ih]

private theorem mapM_map_id {E Z : Type} (f : X → Except E Z) (xs : List X) :
    (xs.map f).mapM id = xs.mapM f := by
  induction xs with
  | nil => rfl
  | cons x xs ih => simp only [List.map_cons, List.mapM_cons, ih, id]

/-- **Earliest error.** With fallible outputs, replaying the final slots in order (what the
macro does after `join_all_bounded`) gives the same result, and so the same first error, as
running `f` over the inputs in order. -/
theorem final_mapM {E Z : Type} {xs : List X} {f : X → Except E Z} {t : St X (Except E Z)}
    (hs : Steps xs f St.init t) (hlen : t.results.length = xs.length)
    (hidle : t.active = []) :
    (t.results.filterMap id).mapM id = xs.mapM f := by
  rw [run_final hs hlen hidle, filterMap_some_map, mapM_map_id]

/-! ## Example: completions out of order

Three inputs, all admitted, then completed in the order 2, 0, 1. The final vector is in input
order. -/

example : Steps [10, 20, 30] (· + 1) St.init ⟨[some 11, some 21, some 31], []⟩ := by
  have s1 := Steps.tail (Steps.refl (xs := [10, 20, 30]) (f := (· + 1)) St.init)
    (Step.admit St.init 10 rfl)
  have s2 := Steps.tail s1 (Step.admit _ 20 rfl)
  have s3 := Steps.tail s2 (Step.admit _ 30 rfl)
  have s4 := Steps.tail s3 (Step.complete _ [(0, 10), (1, 20)] [] 2 30)
  have s5 := Steps.tail s4 (Step.complete _ [] [(1, 20)] 0 10)
  have s6 := Steps.tail s5 (Step.complete _ [] [] 1 20)
  exact s6

end LoopSlots
