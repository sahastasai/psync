import LoopSlots

/-!
# LoopPoll: `JoinAllBounded::poll`'s loop body refines `LoopSlots.Steps` (P5 bridge, R1)

`LoopSlots.Step.admit` gives the new item as `xs[results.length]`. The runtime instead calls
`iter.next()`, which yields `xs[k]` for `k` = the number of items consumed so far. This file
carries `k` as a ghost counter and proves the two agree (obligation R1 of
`panini_401_joinall_poll_map.md`), so every `poll` step is a model step or a run of them:
* abstract admission is one `Step.admit`;
* one ordered abstract sweep that completes the futures `ready` picks is a run of
  `Step.complete`s (`pass_steps`);
* exhaustion (`next() == None`) gives `results.length = xs.length`, the `hlen` of
  `run_final` (R4), so `poll`'s final vector is `xs.map f` (`poll_final`).

Scope: as in `LoopSlots`, tokens and wakers are left out (panics, R3, are in `LoopPanic`), and the runtime side is a
hand model of `src/graph_rt.rs`, not a checked translation. The current Rust `advance`
reuses physical slots and scans them in physical order; `pass` scans the abstract active list.
A relation allowing those orders to differ remains OPEN; see
`docs/research/loop-runtime-boundary.md`. The drift gate pins inputs, not that relation.
-/

namespace LoopPoll

open LoopSlots

variable {X Y : Type}

/-- `poll`'s state: the model bookkeeping plus the ghost count of items `iter` has yielded. -/
structure RSt (X Y : Type) where
  st : St X Y
  consumed : Nat

/-- One abstract ordered sweep over `rest`: a ready future writes its slot and leaves; the others
stay, in order, after `kept`. -/
def pass (f : X → Y) (ready : Nat × X → Bool) :
    List (Option Y) → List (Nat × X) → List (Nat × X) → St X Y
  | results, kept, [] => ⟨results, kept⟩
  | results, kept, p :: rest =>
    if ready p then pass f ready (results.set p.1 (some (f p.2))) kept rest
    else pass f ready results (kept ++ [p]) rest

/-- One iteration of `poll`'s body: admit the item `iter.next()` yields, or run one pass. -/
inductive PollStep (xs : List X) (f : X → Y) : RSt X Y → RSt X Y → Prop
  | admit (r : RSt X Y) (x : X) (hx : xs[r.consumed]? = some x) :
      PollStep xs f r
        ⟨⟨r.st.results ++ [none], r.st.active ++ [(r.st.results.length, x)]⟩, r.consumed + 1⟩
  | sweep (r : RSt X Y) (ready : Nat × X → Bool) :
      PollStep xs f r ⟨pass f ready r.st.results [] r.st.active, r.consumed⟩

inductive PollSteps (xs : List X) (f : X → Y) : RSt X Y → RSt X Y → Prop
  | refl (r : RSt X Y) : PollSteps xs f r r
  | tail {r s t : RSt X Y} : PollSteps xs f r s → PollStep xs f s t → PollSteps xs f r t

/-- The ghost invariant: items consumed = slots allocated, and never more than `xs` has. -/
structure RInv (xs : List X) (r : RSt X Y) : Prop where
  count : r.consumed = r.st.results.length
  le : r.consumed ≤ xs.length

theorem steps_trans {xs : List X} {f : X → Y} {s t u : St X Y}
    (h1 : Steps xs f s t) (h2 : Steps xs f t u) : Steps xs f s u := by
  induction h2 with
  | refl => exact h1
  | tail _ h ih => exact Steps.tail ih h

theorem steps_head {xs : List X} {f : X → Y} {s t u : St X Y}
    (h1 : Step xs f s t) (h2 : Steps xs f t u) : Steps xs f s u :=
  steps_trans (Steps.tail (Steps.refl s) h1) h2

/-- A pass is a run of `complete` steps. -/
theorem pass_steps (xs : List X) (f : X → Y) (ready : Nat × X → Bool) :
    ∀ (rest kept : List (Nat × X)) (results : List (Option Y)),
      Steps xs f ⟨results, kept ++ rest⟩ (pass f ready results kept rest)
  | [], kept, results => by simp only [List.append_nil, pass]; exact Steps.refl _
  | (j, x) :: rest, kept, results => by
    simp only [pass]
    split
    · exact steps_head (Step.complete results kept rest j x) (pass_steps xs f ready rest kept _)
    · have := pass_steps xs f ready rest (kept ++ [(j, x)]) results
      simpa using this

theorem pass_length (f : X → Y) (ready : Nat × X → Bool) :
    ∀ (rest kept : List (Nat × X)) (results : List (Option Y)),
      (pass f ready results kept rest).results.length = results.length
  | [], _, _ => rfl
  | p :: rest, kept, results => by
    simp only [pass]
    split
    · rw [pass_length f ready rest kept, List.length_set]
    · exact pass_length f ready rest _ results

/-- **R1.** Each `poll` step keeps the ghost invariant and is a run of model steps. -/
theorem pollStep_sim {xs : List X} {f : X → Y} {r t : RSt X Y}
    (hi : RInv xs r) (h : PollStep xs f r t) : RInv xs t ∧ Steps xs f r.st t.st := by
  cases h with
  | admit x hx =>
    have hlt : r.consumed < xs.length := by
      rcases Nat.lt_or_ge r.consumed xs.length with h | h
      · exact h
      · simp [List.getElem?_eq_none h] at hx
    refine ⟨⟨by simp [hi.count], by show r.consumed + 1 ≤ xs.length; omega⟩, ?_⟩
    rw [hi.count] at hx
    exact Steps.tail (Steps.refl _) (Step.admit r.st x hx)
  | sweep ready =>
    refine ⟨⟨?_, hi.le⟩, ?_⟩
    · show r.consumed = (pass f ready r.st.results [] r.st.active).results.length
      rw [pass_length]; exact hi.count
    · have := pass_steps xs f ready r.st.active [] r.st.results
      rw [List.nil_append] at this
      exact this

theorem pollSteps_sim {xs : List X} {f : X → Y} {r t : RSt X Y}
    (hi : RInv xs r) (h : PollSteps xs f r t) : RInv xs t ∧ Steps xs f r.st t.st := by
  induction h with
  | refl => exact ⟨hi, Steps.refl _⟩
  | tail _ h ih =>
    have ⟨hi', hs'⟩ := pollStep_sim ih.1 h
    exact ⟨hi', steps_trans ih.2 hs'⟩

/-- **R4 + R5.** From the start, once `iter` is exhausted (`xs[consumed]? = none`) and nothing is
in flight, `poll`'s slots are `xs.map f` in input order. -/
theorem poll_final {xs : List X} {f : X → Y} {t : RSt X Y}
    (h : PollSteps xs f ⟨St.init, 0⟩ t) (hexh : xs[t.consumed]? = none)
    (hidle : t.st.active = []) :
    t.st.results = xs.map (fun x => some (f x)) := by
  have ⟨hi, hs⟩ := pollSteps_sim ⟨rfl, Nat.zero_le _⟩ h
  have hge : xs.length ≤ t.consumed := by
    rcases Nat.lt_or_ge t.consumed xs.length with hl | hl
    · simp [List.getElem?_eq_getElem hl] at hexh
    · exact hl
  exact run_final hs (by have := hi.le; have := hi.count; omega) hidle

end LoopPoll

#print axioms LoopPoll.pollSteps_sim
#print axioms LoopPoll.poll_final
