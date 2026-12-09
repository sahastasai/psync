import LoopSlots
import LoopPerm

/-!
# LoopBridge: the `join_all_bounded` completion trace is a permutation (P3 bridge)

`LoopPerm.prefetch_correct_perm` needs the prefixes to run in an order that is a permutation of
`upTo p n`. This file shows the `LoopSlots` model of `JoinAllBounded::poll` produces exactly such
an order. `TSteps` is `LoopSlots.Steps` with each completion recorded as `(slot, input)` in the
order it happened. The invariant `trace_perm_inv` says "completed slots, then in-flight slots, are
a permutation of the admitted slots `0, …, results.length - 1`". At the end (all inputs admitted,
nothing in flight) the completed slots are a permutation of `List.range n` (`trace_perm_range`).
So each admitted item completes exactly once, and `join_prefetch_correct` applies
`prefetch_correct_perm` to the trace.

**Scope.** Model only, like `LoopSlots`: hand-written from `src/graph_rt.rs`, with no mechanical
link to the Rust (`gen_ok`/P5 stays OPEN). Item `j`'s prefix is modelled as `p j`.

    lake build PsyncVerify
-/

namespace LoopSlots

variable {X Y : Type}

/-- `Steps` with a trace: each completion appends its `(slot, input)` to the trace. -/
inductive TSteps (xs : List X) (f : X → Y) : St X Y → List (Nat × X) → St X Y → Prop
  | refl (s : St X Y) : TSteps xs f s [] s
  | admit {s t : St X Y} {tr : List (Nat × X)} (x : X) :
      TSteps xs f s tr t → xs[t.results.length]? = some x →
      TSteps xs f s tr ⟨t.results ++ [none], t.active ++ [(t.results.length, x)]⟩
  | complete {s : St X Y} {tr : List (Nat × X)} (results : List (Option Y))
      (a b : List (Nat × X)) (j : Nat) (x : X) :
      TSteps xs f s tr ⟨results, a ++ (j, x) :: b⟩ →
      TSteps xs f s (tr ++ [(j, x)]) ⟨results.set j (some (f x)), a ++ b⟩

/-- Forgetting the trace gives a run of the untraced model. -/
theorem TSteps.steps {xs : List X} {f : X → Y} {s t : St X Y} {tr : List (Nat × X)}
    (h : TSteps xs f s tr t) : Steps xs f s t := by
  induction h with
  | refl => exact Steps.refl _
  | admit x _ hx ih => exact Steps.tail ih (Step.admit _ x hx)
  | complete results a b j x _ ih => exact Steps.tail ih (Step.complete results a b j x)

/-- The trace invariant: completed slots then in-flight slots are a permutation of the
admitted slots `0, …, results.length - 1`. -/
theorem trace_perm_inv {xs : List X} {f : X → Y} {tr : List (Nat × X)} {t : St X Y}
    (h : TSteps xs f St.init tr t) :
    (tr.map Prod.fst ++ t.active.map Prod.fst).Perm (List.range t.results.length) := by
  induction h with
  | refl => simp [St.init]
  | admit x _ _ ih =>
    simp only [List.length_append, List.length_singleton, List.range_succ, List.map_append,
      List.map_singleton, ← List.append_assoc]
    exact ih.append_right _
  | complete results a b j x _ ih =>
    simp only [List.length_set, List.map_append, List.map_cons, List.append_assoc] at ih ⊢
    exact (List.Perm.append_left _ (List.perm_middle (l₁ := a.map Prod.fst) (l₂ := b.map Prod.fst)).symm).trans ih

/-- **Each admitted item completes once.** At the end of a run (every input admitted, nothing
in flight) the completed slots are a permutation of `0, …, n-1`. -/
theorem trace_perm_range {xs : List X} {f : X → Y} {tr : List (Nat × X)} {t : St X Y}
    (h : TSteps xs f St.init tr t) (hlen : t.results.length = xs.length)
    (hidle : t.active = []) :
    (tr.map Prod.fst).Perm (List.range xs.length) := by
  have := trace_perm_inv h
  rw [hidle, hlen] at this
  simpa using this

end LoopSlots

namespace Psync

variable {Loc Val : Type}

/-- `upTo` is `p` over `List.range`. -/
theorem upTo_eq_map_range (p : Nat → Op Loc Val) (n : Nat) :
    upTo p n = (List.range n).map p := by
  induction n with
  | zero => rfl
  | succ n ih => simp [upTo, ih, List.range_succ]

/-- $$\text{a finished } \mathtt{join\_all\_bounded} \text{ run with trace } tr \implies
[\![ p_{tr}\, r_{<n} ]\!](s) = [\![ \mathrm{seqLoop}(n) ]\!](s)$$
Running the prefixes in the completion order of any finished `JoinAllBounded` run, then the rests
in item order, gives the sequential loop's state, under `prefetch_correct`'s independence
hypotheses. The outputs land in input order as well (`LoopSlots.run_final`). The run hypotheses
`hrun`, `hlen`, `hidle` are satisfiable for every `xs` (`LoopSlots.join_run_exists`), so this is not vacuous. -/
theorem join_prefetch_correct {X Y : Type} {xs : List X} {f : X → Y}
    {tr : List (Nat × X)} {t : LoopSlots.St X Y}
    (hrun : LoopSlots.TSteps xs f LoopSlots.St.init tr t)
    (hlen : t.results.length = xs.length) (hidle : t.active = [])
    (p r : Nat → Op Loc Val)
    (hp : ∀ i j, i < j → j < xs.length → Independent (p i) (p j))
    (h : ∀ i j, i < j → j < xs.length → Independent (r i) (p j)) (s : State Loc Val) :
    runAll (tr.map (fun c => p c.1) ++ upTo r xs.length) s = runAll (seqLoop p r xs.length) s ∧
      t.results = xs.map (fun x => some (f x)) := by
  refine ⟨?_, LoopSlots.run_final hrun.steps hlen hidle⟩
  have hperm : (upTo p xs.length).Perm (tr.map (fun c => p c.1)) := by
    rw [upTo_eq_map_range, show (fun c : Nat × X => p c.1) = p ∘ Prod.fst from rfl,
      ← List.map_map]
    exact ((LoopSlots.trace_perm_range hrun hlen hidle).map p).symm
  exact prefetch_correct_perm p r xs.length hp h hperm s

end Psync

#print axioms LoopSlots.trace_perm_range
#print axioms Psync.join_prefetch_correct
namespace LoopSlots
variable {X Y : Type}

/-- Admitting then completing items one at a time reaches the first `k` outputs, nothing in flight. -/
theorem tsteps_seq (xs : List X) (f : X → Y) :
    ∀ k, k ≤ xs.length → ∃ tr, TSteps xs f St.init tr ⟨(xs.take k).map (fun x => some (f x)), []⟩
  | 0, _ => ⟨[], by simpa using TSteps.refl (xs := xs) (f := f) St.init⟩
  | k + 1, hk => by
    obtain ⟨tr, h⟩ := tsteps_seq xs f k (by omega)
    have hkl : k < xs.length := by omega
    have hlen : ((xs.take k).map (fun x => some (f x))).length = k := by simp; omega
    have hx : xs[((xs.take k).map (fun x => some (f x))).length]? = some xs[k] := by
      rw [hlen]; simp [hkl]
    have h2 := TSteps.complete (xs := xs) (f := f) _ [] [] _ _ (TSteps.admit _ h hx)
    have e : ((xs.take k).map (fun x => some (f x)) ++ [none]).set
        ((xs.take k).map (fun x => some (f x))).length (some (f xs[k])) =
        (xs.take (k + 1)).map (fun x => some (f x)) := by
      rw [List.set_append_right _ _ (Nat.le_refl _), Nat.sub_self]
      rw [List.take_succ, List.getElem?_eq_getElem hkl, List.map_append]
      rfl
    rw [e, List.nil_append] at h2
    exact ⟨_, h2⟩

/-- Non-vacuity of `join_prefetch_correct`: for every input list a finished traced run exists
(all inputs admitted, nothing in flight), so its run hypotheses `hrun`, `hlen`, `hidle` are satisfiable. -/
theorem join_run_exists (xs : List X) (f : X → Y) :
    ∃ tr t, TSteps xs f St.init tr t ∧ t.results.length = xs.length ∧ t.active = [] := by
  obtain ⟨tr, h⟩ := tsteps_seq xs f xs.length (Nat.le_refl _)
  exact ⟨tr, _, h, by simp, rfl⟩

end LoopSlots

#print axioms LoopSlots.join_run_exists
