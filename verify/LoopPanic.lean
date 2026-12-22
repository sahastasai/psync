import LoopPoll

/-!
# LoopPanic: a panic in `JoinAllBounded::poll` gives the sequential loop's first panic (R3)

Board #413. Obligation R3 of `panini_401_joinall_poll_map.md`. In `src/graph_rt.rs`, a
future that panics writes `Some(Err(payload))` to its slot and sets `iter = None`, so nothing new
starts (`advance` sets `panicked`, then clears `iter`). `poll` returns once nothing is in flight; the macro then
replays the slots in order and rethrows the first `Err`.

Each input's outcome is `g x : Except P Z` (`error` = panic), a pure, total function of the input,
as in `LoopSlots`. The theorem `poll_panic_final`: whether `poll` ends by exhaustion or by a
panic, the in-order replay of its slots equals `xs.mapM g`, the sequential loop, which stops at
the first panic in input order. Tokens and wakers are left out; the runtime side is a hand model.
-/

namespace LoopPanic

open LoopSlots LoopPoll

variable {X P Z : Type}

def bad : Except P Z → Bool
  | .error _ => true
  | .ok _ => false

/-- `poll`'s state with the stop flag: `true` once a panic has been caught (`iter = None`). -/
structure PSt (X P Z : Type) where
  r : RSt X (Except P Z)
  stopped : Bool

def PSt.init : PSt X P Z := ⟨⟨St.init, 0⟩, false⟩

/-- Admission only while not stopped; a pass stops admission if it completes a panicking item. -/
inductive PStep (xs : List X) (g : X → Except P Z) : PSt X P Z → PSt X P Z → Prop
  | admit (s : PSt X P Z) (x : X) (hs : s.stopped = false) (hx : xs[s.r.consumed]? = some x) :
      PStep xs g s ⟨⟨⟨s.r.st.results ++ [none], s.r.st.active ++ [(s.r.st.results.length, x)]⟩,
        s.r.consumed + 1⟩, false⟩
  | sweep (s : PSt X P Z) (ready : Nat × X → Bool) :
      PStep xs g s ⟨⟨pass g ready s.r.st.results [] s.r.st.active, s.r.consumed⟩,
        s.stopped || s.r.st.active.any (fun p => ready p && bad (g p.2))⟩

inductive PSteps (xs : List X) (g : X → Except P Z) : PSt X P Z → PSt X P Z → Prop
  | refl (s : PSt X P Z) : PSteps xs g s s
  | tail {s t u : PSt X P Z} : PSteps xs g s t → PStep xs g t u → PSteps xs g s u

/-- Forgetting the flag, a step is a `LoopPoll` step. -/
theorem pstep_poll {xs : List X} {g : X → Except P Z} {s t : PSt X P Z} (h : PStep xs g s t) :
    PollStep xs g s.r t.r := by
  cases h with
  | admit x _ hx => exact PollStep.admit s.r x hx
  | sweep ready => exact PollStep.sweep s.r ready

/-- The stop flag's witness: an admitted input that panics. -/
def Stopped (xs : List X) (g : X → Except P Z) (s : PSt X P Z) : Prop :=
  s.stopped = true → ∃ j x e, j < s.r.st.results.length ∧ xs[j]? = some x ∧ g x = .error e

theorem stopped_step {xs : List X} {g : X → Except P Z} {s t : PSt X P Z}
    (hi : Inv xs g s.r.st) (hs : Stopped xs g s) (h : PStep xs g s t) : Stopped xs g t := by
  cases h with
  | admit => intro h; simp at h
  | sweep ready =>
    intro hst
    simp only [pass_length]
    rw [Bool.or_eq_true] at hst
    rcases hst with h1 | h1
    · exact hs h1
    · have ⟨⟨j, x⟩, hm, hb⟩ := List.any_eq_true.1 h1
      have ⟨hx, hr⟩ := hi.active_ok j x hm
      have hj := (List.getElem?_eq_some_iff.1 hr).1
      simp only [Bool.and_eq_true] at hb
      cases hg : g x with
      | ok _ => simp [hg, bad] at hb
      | error e => exact ⟨j, x, e, hj, hx, hg⟩

/-- From the start: the flag has its witness, and the run is a `LoopPoll` run. -/
theorem psteps_sim {xs : List X} {g : X → Except P Z} {t : PSt X P Z}
    (h : PSteps xs g PSt.init t) : Stopped xs g t ∧ PollSteps xs g ⟨St.init, 0⟩ t.r := by
  induction h with
  | refl => exact ⟨fun h => by simp [PSt.init] at h, PollSteps.refl _⟩
  | tail _ h ih =>
    have hi := inv_steps (inv_init xs g) (pollSteps_sim ⟨rfl, Nat.zero_le _⟩ ih.2).2
    exact ⟨stopped_step hi ih.1 h, PollSteps.tail ih.2 (pstep_poll h)⟩

/-- With nothing in flight, the `k` slots are the outputs of the first `k` inputs. -/
theorem prefix_eq_map {Y : Type} {f : X → Y} {xs : List X} {s : St X Y} (hi : Inv xs f s)
    (hidle : s.active = []) :
    s.results = (xs.take s.results.length).map (fun x => some (f x)) := by
  apply List.ext_getElem?
  intro j
  rw [List.getElem?_map, List.getElem?_take]
  rcases Nat.lt_or_ge j s.results.length with hj | hj
  · have hsome : s.results[j]? = some s.results[j] := List.getElem?_eq_getElem hj
    simp only [hj, if_true]
    cases hv : s.results[j] with
    | none =>
      rw [hv] at hsome
      have ⟨x, hm⟩ := hi.empty_active j hsome
      simp [hidle] at hm
    | some y =>
      rw [hv] at hsome
      have ⟨x, hx, hy⟩ := hi.filled_ok j y hsome
      simp [hsome, hx, hy]
  · rw [List.getElem?_eq_none hj]
    simp [Nat.not_lt.2 hj]

/-- A panic among the first `k` inputs: the loop over them fails exactly as the whole loop. -/
theorem mapM_take_of_error (g : X → Except P Z) :
    ∀ (xs : List X) (j k : Nat) (x : X) (e : P), xs[j]? = some x → g x = .error e → j < k →
      (xs.take k).mapM g = xs.mapM g
  | [], _, _, _, _, hx, _, _ => by simp at hx
  | _ :: _, _, 0, _, _, _, _, hk => absurd hk (Nat.not_lt_zero _)
  | y :: ys, 0, k + 1, x, e, hx, hg, _ => by
    simp only [List.getElem?_cons_zero, Option.some.injEq] at hx
    subst hx
    simp only [List.take_succ_cons, List.mapM_cons, hg]; rfl
  | y :: ys, j + 1, k + 1, x, e, hx, hg, hk => by
    simp only [List.getElem?_cons_succ] at hx
    have ih := mapM_take_of_error g ys j k x e hx hg (by omega)
    simp only [List.take_succ_cons, List.mapM_cons, ih]

private theorem filterMap_some_map {W : Type} (g : X → W) (xs : List X) :
    (xs.map (fun x => some (g x))).filterMap id = xs.map g := by
  induction xs with
  | nil => rfl
  | cons x xs ih => simp only [List.map_cons, List.filterMap_cons, id, ih]

private theorem mapM_map_id (f : X → Except P Z) (xs : List X) :
    (xs.map f).mapM id = xs.mapM f := by
  induction xs with
  | nil => rfl
  | cons x xs ih => simp only [List.map_cons, List.mapM_cons, ih, id]

/-- **R3.** From the start, once nothing is in flight and admission has ended, by a panic or by
exhaustion, replaying `poll`'s slots in order is the sequential loop `xs.mapM g`. -/
theorem poll_panic_final {xs : List X} {g : X → Except P Z} {t : PSt X P Z}
    (h : PSteps xs g PSt.init t) (hidle : t.r.st.active = [])
    (hdone : t.stopped = true ∨ xs[t.r.consumed]? = none) :
    (t.r.st.results.filterMap id).mapM id = xs.mapM g := by
  have ⟨hstop, hp⟩ := psteps_sim h
  have ⟨hri, hs⟩ := pollSteps_sim ⟨rfl, Nat.zero_le _⟩ hp
  rw [prefix_eq_map (inv_steps (inv_init xs g) hs) hidle, filterMap_some_map, mapM_map_id]
  rcases hdone with hd | hd
  · have ⟨j, x, e, hj, hx, hg⟩ := hstop hd
    exact mapM_take_of_error g xs j _ x e hx hg hj
  · have hge : xs.length ≤ t.r.consumed := by
      rcases Nat.lt_or_ge t.r.consumed xs.length with hl | hl
      · simp [List.getElem?_eq_getElem hl] at hd
      · exact hl
    rw [List.take_of_length_le (by have := hri.count; omega)]

/-! ## Mutant: stopping admission without a panic breaks R3

`MStep` stops admission after any pass, panic or not. Two inputs, no panics: admit the first,
complete it, stop. Nothing is in flight and admission has ended, yet the replay is `ok [1]`,
not the loop's `ok [1, 2]`. -/

inductive MStep (xs : List X) (g : X → Except P Z) : PSt X P Z → PSt X P Z → Prop
  | admit (s : PSt X P Z) (x : X) (hs : s.stopped = false) (hx : xs[s.r.consumed]? = some x) :
      MStep xs g s ⟨⟨⟨s.r.st.results ++ [none], s.r.st.active ++ [(s.r.st.results.length, x)]⟩,
        s.r.consumed + 1⟩, false⟩
  | sweep (s : PSt X P Z) (ready : Nat × X → Bool) :
      MStep xs g s ⟨⟨pass g ready s.r.st.results [] s.r.st.active, s.r.consumed⟩, true⟩

example : ∃ s t : PSt Nat Unit Nat,
    MStep [1, 2] (fun x => .ok x) PSt.init s ∧ MStep [1, 2] (fun x => .ok x) s t ∧
    t.r.st.active = [] ∧ t.stopped = true ∧
    (t.r.st.results.filterMap id).mapM id ≠ [1, 2].mapM (fun x => (.ok x : Except Unit Nat)) :=
  ⟨_, _, MStep.admit PSt.init 1 rfl rfl, MStep.sweep _ (fun _ => true), rfl, rfl, fun h => by
    have := congrArg (fun r : Except Unit (List Nat) => match r with
      | .ok l => l.length | .error _ => 0) h
    exact absurd this (by decide)⟩

/-! ## Non-vacuity: the panic branch of `poll_panic_final` is reachable

Two inputs, the first panics: admit it, sweep it. Admission stops with the second input never
consumed, so `hidle` and the left disjunct of `hdone` hold while the right one fails. -/

example : ∃ t : PSt Nat Unit Nat,
    PSteps [1, 2] (fun x => if x = 1 then .error () else .ok x) PSt.init t ∧
    t.r.st.active = [] ∧ t.stopped = true ∧ [1, 2][t.r.consumed]? ≠ none :=
  ⟨_, .tail (.tail (.refl _) (PStep.admit PSt.init 1 rfl rfl)) (PStep.sweep _ (fun _ => true)),
    rfl, rfl, by decide⟩

end LoopPanic

#print axioms LoopPanic.psteps_sim
#print axioms LoopPanic.poll_panic_final
