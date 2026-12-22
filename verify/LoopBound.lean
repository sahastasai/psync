import LoopSlots

/-!
# LoopBound: `JoinAllBounded`'s admission bound refines the slot model

`JoinAllBounded::poll` (`src/graph_rt.rs`) admits a new future only while fewer than `bound` are
in flight. `LoopSlots.Step` leaves admission unconstrained. Obligation note #401 claimed the bound
"needs no model counterpart"; this file proves it:
- `bsteps_steps`: every bounded run is a `LoopSlots` run, so `run_final`/`final_mapM` apply;
- `bsteps_bound`: at most `b` futures are ever in flight;
- `bounded_run_exists`: for `b ≥ 1` a finished bounded run exists (the results are not vacuous);
- `bound_zero_no_finish` (mutant): with `b = 0` no bounded run finishes.
Tokens and wakers stay out of scope; the runtime side is a hand model.
-/

namespace LoopBound

open LoopSlots

variable {X Y : Type}

/-- `LoopSlots.Step` with admission allowed only while fewer than `b` futures are active. -/
inductive BStep (b : Nat) (xs : List X) (f : X → Y) : St X Y → St X Y → Prop
  | admit (s : St X Y) (x : X) (hb : s.active.length < b) (hx : xs[s.results.length]? = some x) :
      BStep b xs f s ⟨s.results ++ [none], s.active ++ [(s.results.length, x)]⟩
  | complete (results : List (Option Y)) (a c : List (Nat × X)) (j : Nat) (x : X) :
      BStep b xs f ⟨results, a ++ (j, x) :: c⟩ ⟨results.set j (some (f x)), a ++ c⟩

inductive BSteps (b : Nat) (xs : List X) (f : X → Y) : St X Y → St X Y → Prop
  | refl (s : St X Y) : BSteps b xs f s s
  | tail {s t u : St X Y} : BSteps b xs f s t → BStep b xs f t u → BSteps b xs f s u

variable {b : Nat} {xs : List X} {f : X → Y}

theorem bstep_step {s t : St X Y} (h : BStep b xs f s t) : Step xs f s t := by
  cases h with
  | admit s x _ hx => exact Step.admit s x hx
  | complete r a c j x => exact Step.complete r a c j x

theorem bsteps_steps {s t : St X Y} (h : BSteps b xs f s t) : Steps xs f s t := by
  induction h with
  | refl => exact Steps.refl _
  | tail _ h2 ih => exact Steps.tail ih (bstep_step h2)

theorem bstep_bound {s t : St X Y} (h : BStep b xs f s t) (hs : s.active.length ≤ b) :
    t.active.length ≤ b := by
  cases h with
  | admit s x hb _ => simp; omega
  | complete r a c j x => simp at hs ⊢; omega

theorem bsteps_bound {s t : St X Y} (h : BSteps b xs f s t) (hs : s.active.length ≤ b) :
    t.active.length ≤ b := by
  induction h with
  | refl => exact hs
  | tail _ h2 ih => exact bstep_bound h2 ih

/-- A finished bounded run yields the outputs in input order. -/
theorem bounded_final {t : St X Y} (h : BSteps b xs f St.init t)
    (hlen : t.results.length = xs.length) (hidle : t.active = []) :
    t.results = xs.map (fun x => some (f x)) :=
  run_final (bsteps_steps h) hlen hidle

/-- With `b ≥ 1`, admitting then completing one item at a time reaches the first `k` outputs. -/
theorem bsteps_seq (hb : 0 < b) (xs : List X) (f : X → Y) :
    ∀ k, k ≤ xs.length → BSteps b xs f St.init ⟨(xs.take k).map (fun x => some (f x)), []⟩
  | 0, _ => by simpa using BSteps.refl (b := b) (xs := xs) (f := f) St.init
  | k + 1, hk => by
    have h := bsteps_seq hb xs f k (by omega)
    have hkl : k < xs.length := by omega
    have hlen : ((xs.take k).map (fun x => some (f x))).length = k := by simp; omega
    have hx : xs[((xs.take k).map (fun x => some (f x))).length]? = some xs[k] := by
      rw [hlen]; simp [hkl]
    have h1 := BSteps.tail h (BStep.admit _ _ (by simpa using hb) hx)
    have h2 := BSteps.tail h1 (BStep.complete (b := b) (xs := xs) (f := f) _ [] [] _ _)
    have e : ((xs.take k).map (fun x => some (f x)) ++ [none]).set
        ((xs.take k).map (fun x => some (f x))).length (some (f xs[k])) =
        (xs.take (k + 1)).map (fun x => some (f x)) := by
      rw [List.set_append_right _ _ (Nat.le_refl _), Nat.sub_self]
      rw [List.take_succ, List.getElem?_eq_getElem hkl, List.map_append]
      rfl
    rw [e, List.nil_append] at h2
    exact h2

/-- Non-vacuity: for `b ≥ 1` every input list has a finished bounded run. -/
theorem bounded_run_exists (hb : 0 < b) (xs : List X) (f : X → Y) :
    ∃ t, BSteps b xs f St.init t ∧ t.results.length = xs.length ∧ t.active = [] :=
  ⟨_, bsteps_seq hb xs f xs.length (Nat.le_refl _), by simp, rfl⟩

/-- With bound `0` only a completion can fire, so the source has a future in flight. -/
theorem bstep0_active {s t : St X Y} (h : BStep 0 xs f s t) : s.active ≠ [] := by
  cases h with
  | admit _ _ hb _ => simp at hb
  | complete => simp

/-- Mutant: with bound `0` nothing is admitted, so no run on a nonempty list finishes. -/
theorem bound_zero_stuck {t : St X Y} (h : BSteps 0 xs f St.init t) : t = St.init := by
  induction h with
  | refl => rfl
  | tail _ h2 ih =>
    subst ih
    exact absurd rfl (bstep0_active h2)

theorem bound_zero_no_finish (x : X) (xs : List X) (t : St X Y)
    (h : BSteps 0 (x :: xs) f St.init t) : t.results.length ≠ (x :: xs).length := by
  rw [bound_zero_stuck h]; simp [St.init]

end LoopBound
