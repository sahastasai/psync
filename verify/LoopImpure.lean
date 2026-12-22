import LoopSlots

/-!
# LoopImpure: the purity premise of `run_final` is load-bearing (obligation R2)

`LoopSlots.Step.complete` writes `f x`: an item's output depends on its input alone. In the Rust
this holds because the future is built at admission from a pure, total prefix (obligation R2 of
`handoff/panini_401_joinall_poll_map.md`, a construal read from source).

Here a completion may also read shared state: the number of completions so far. Two legal
completion orders then finish with different vectors, so no pure `f` describes both, and
`run_final`'s conclusion fails for at least one of them. Dropping R2 is therefore not free.
-/

namespace LoopImpure

open LoopSlots

/-- `LoopSlots.Step`, except that a completion writes `g x done`, where `done` counts earlier
completions (state shared by all futures). -/
inductive Step {X Y : Type} (xs : List X) (g : X → Nat → Y) : St X Y × Nat → St X Y × Nat → Prop
  | admit (s : St X Y) (c : Nat) (x : X) (hx : xs[s.results.length]? = some x) :
      Step xs g (s, c) (⟨s.results ++ [none], s.active ++ [(s.results.length, x)]⟩, c)
  | complete (results : List (Option Y)) (a b : List (Nat × X)) (j c : Nat) (x : X) :
      Step xs g (⟨results, a ++ (j, x) :: b⟩, c) (⟨results.set j (some (g x c)), a ++ b⟩, c + 1)

/-- Any number of steps. -/
inductive Steps {X Y : Type} (xs : List X) (g : X → Nat → Y) : St X Y × Nat → St X Y × Nat → Prop
  | refl (s) : Steps xs g s s
  | tail {s t u} : Steps xs g s t → Step xs g t u → Steps xs g s u

/-- The witness body: input plus completions so far. -/
def g (x c : Nat) : Nat := x + c

/-- Admit both items, complete item 0 then item 1: `[10, 21]`. -/
theorem run_in_order :
    Steps [10, 20] g (St.init, 0) (⟨[some 10, some 21], []⟩, 2) :=
  .tail (.tail (.tail (.tail (.refl _) (.admit _ 0 10 rfl)) (.admit _ 0 20 rfl))
    (.complete _ [] [(1, 20)] 0 0 10)) (.complete _ [] [] 1 1 20)

/-- Admit both items, complete item 1 then item 0: `[11, 20]`. -/
theorem run_reversed :
    Steps [10, 20] g (St.init, 0) (⟨[some 11, some 20], []⟩, 2) :=
  .tail (.tail (.tail (.tail (.refl _) (.admit _ 0 10 rfl)) (.admit _ 0 20 rfl))
    (.complete _ [(0, 10)] [] 1 0 20)) (.complete _ [] [] 0 1 10)

/-- Dropping R2 permits a counterexample: no pure `f` gives the input-order map for both
finished runs, though both admit every input and end idle. This does not say every impure body
is order-dependent. -/
theorem no_pure_f :
    ¬ ∃ f : Nat → Nat, [some 10, some 21] = [10, 20].map (fun x => some (f x)) ∧
      [some 11, some 20] = [10, 20].map (fun x => some (f x)) := by
  rintro ⟨f, h1, h2⟩
  simp only [List.map_cons, List.map_nil, List.cons.injEq, Option.some.injEq] at h1 h2
  omega

end LoopImpure

#print axioms LoopImpure.run_in_order
#print axioms LoopImpure.run_reversed
#print axioms LoopImpure.no_pure_f
