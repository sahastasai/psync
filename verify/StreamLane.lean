import LoopLane

/-!
# Streamed rests as a member of the family (`LaneInv`)

`LoopLane.lean` puts psync's prefetched loop in the family with one starting condition: the prefix
level has run, so every item's prefetched value is in the buffer before the first rest
(`Prefetched`). A loop under `#[psync::stream]` starts its rests earlier: before item `i`'s rest
runs, *some* prefixes have finished, item `i`'s among them, and the others are still running.

Here the buffer holds `Option B`: `none` while an item's prefix has not finished.

* `fill f n js`: the prefixes of the items in `js` that have not finished yet finish now, each
  computing its value from the current state. A prefix only reads, as `Cfg` says (`f` and `R`).
* `streamModel`, psync's streamed loop: step `i` first lets the prefixes in `i :: fills i` finish
  (`fills` is any schedule: which prefixes the join happened to complete before item `i`'s turn),
  then runs item `i`'s rest with the buffered value.
* `streamSpec`, the loop as written, carrying the same buffer as a ghost: the same fills, but the
  rest uses `f i s`, computed now. Its state is exactly the loop's (`streamSpec_state`).
* `Inv c i`: **every buffered value of a later item equals what its prefix would compute now.**
  It holds at the start for an empty buffer, a fill keeps it, and a rest keeps it because no rest
  writes what a later prefix reads (`indep`).

`stream_correct` is `family_inv` for this lane, and `stream_state_correct` says the streamed
loop's state is the loop as written's, for every schedule of fills.
-/

namespace PsyncLoop

variable {Loc Val B : Type}

/-- The prefixes of the items in `js`, below `n` and not finished yet, finish now: each computes
its value from the current state. -/
def fill (n : Nat) (f : Nat → (Loc → Val) → B) (js : List Nat)
    (w : (Loc → Val) × (Nat → Option B)) : (Loc → Val) × (Nat → Option B) :=
  (w.1, fun j => if j ∈ js ∧ j < n ∧ (w.2 j).isNone then some (f j w.1) else w.2 j)

/-- psync's streamed loop: item `i`'s turn lets the prefixes in `i :: fills i` finish, then runs
item `i`'s rest with its buffered value. -/
def streamModel (n : Nat) (f : Nat → (Loc → Val) → B) (g : Nat → B → (Loc → Val) → (Loc → Val))
    (fills : Nat → List Nat) (i : Nat) (w : (Loc → Val) × (Nat → Option B)) :
    (Loc → Val) × (Nat → Option B) :=
  if i < n then
    let w' := fill n f (i :: fills i) w
    match w'.2 i with
    | some v => (g i v w'.1, w'.2)
    | none => w'
  else w

/-- The loop as written, with the streamed loop's buffer carried as a ghost: the same fills, but
the rest uses the prefix's value computed now. -/
def streamSpec (n : Nat) (f : Nat → (Loc → Val) → B) (g : Nat → B → (Loc → Val) → (Loc → Val))
    (fills : Nat → List Nat) (i : Nat) (w : (Loc → Val) × (Nat → Option B)) :
    (Loc → Val) × (Nat → Option B) :=
  if i < n then
    let w' := fill n f (i :: fills i) w
    (g i (f i w'.1) w'.1, w'.2)
  else w

/-- Every buffered value of an item from `i` on equals what its prefix computes now. -/
def StreamFresh (n : Nat) (f : Nat → (Loc → Val) → B) (i : Nat)
    (w : (Loc → Val) × (Nat → Option B)) : Prop :=
  ∀ j, i ≤ j → j < n → ∀ v, w.2 j = some v → v = f j w.1

/-- $$\mathrm{StreamFresh}_i(w) \implies \mathrm{StreamFresh}_i(\mathrm{fill}(js, w))$$

A fill keeps the buffer fresh: what it adds is computed from the current state. -/
theorem fresh_fill {n : Nat} {f : Nat → (Loc → Val) → B} {i : Nat} {js : List Nat}
    {w : (Loc → Val) × (Nat → Option B)} (h : StreamFresh n f i w) : StreamFresh n f i (fill n f js w) := by
  intro j hij hj v hv
  simp only [fill] at hv ⊢
  split at hv
  · exact (Option.some.inj hv).symm
  · exact h j hij hj v hv

/-- $$i < n \implies \exists v,\ \mathrm{fill}(i :: js, w)_2(i) = \mathsf{some}\ v$$

Item `i`'s turn always finds its prefix finished. -/
theorem fill_self {n : Nat} {f : Nat → (Loc → Val) → B} {i : Nat} {js : List Nat}
    {w : (Loc → Val) × (Nat → Option B)} (hi : i < n) :
    ∃ v, (fill n f (i :: js) w).2 i = some v := by
  simp only [fill]
  cases h : w.2 i with
  | none => exact ⟨f i w.1, by simp [h, hi]⟩
  | some v => exact ⟨v, by simp [h]⟩

/-- The streamed loop lane, for a loop psync accepts and any schedule of fills. -/
def streamLane (Loc Val B : Type) : LaneInv where
  Config := Cfg Loc Val B × (Nat → List Nat)
  World _ := (Loc → Val) × (Nat → Option B)
  spec c := streamSpec c.1.n c.1.f c.1.g c.2
  model c := streamModel c.1.n c.1.f c.1.g c.2
  impl c := streamModel c.1.n c.1.f c.1.g c.2
  Init c := StreamFresh c.1.n c.1.f 0
  Inv c i := StreamFresh c.1.n c.1.f i
  init_inv _ _ h := h
  keep c i w h := by
    simp only [streamSpec]
    split
    · rename_i hi
      have hf := fresh_fill (js := i :: c.2 i) h
      intro j hij hj v hv
      -- `v` was fresh before the rest; the rest writes nothing item `j`'s prefix reads.
      rw [hf j (Nat.le_of_succ_le hij) hj v hv]
      exact c.1.f_dep j _ _ fun l hr =>
        (c.1.g_frame i _ _ l fun hw => c.1.indep i j hij hj l hw hr).symm
    · exact fun j hij hj => h j (Nat.le_of_succ_le hij) hj
  step_ok c i w h := by
    simp only [streamSpec, streamModel]
    split
    · rename_i hi
      obtain ⟨v, hv⟩ := fill_self (f := c.1.f) (js := c.2 i) (w := w) hi
      have hfr := fresh_fill (js := i :: c.2 i) h i (Nat.le_refl i) hi v hv
      simp only [hv, hfr]
    · rfl
  gen_ok _ _ _ _ := rfl

/-- $$\mathrm{StreamFresh}_0(w) \implies \mathrm{run}(\mathrm{streamModel}, k, w) = \mathrm{run}(\mathrm{streamSpec}, k, w)$$

**The family theorem for streamed rests.** For every accepted loop and every schedule of which
prefixes finish before each item's turn, psync's streamed loop runs as the loop as written with a
ghost buffer, from any start whose buffered values are fresh (an empty buffer is). -/
theorem stream_correct (c : Cfg Loc Val B) (fills : Nat → List Nat) (k : Nat)
    (w : (Loc → Val) × (Nat → Option B)) (h : StreamFresh c.n c.f 0 w) :
    run (streamModel c.n c.f c.g fills) k w = run (streamSpec c.n c.f c.g fills) k w :=
  family_inv (streamLane Loc Val B) (c, fills) k w h

/-- $$\mathrm{run}(\mathrm{streamSpec}, k, w)_1 = \mathrm{run}(\mathrm{specStep}, k, (w_1, b))_1$$

The ghost buffer never reaches the state: the spec's state is the loop as written's. -/
theorem streamSpec_state (c : Cfg Loc Val B) (fills : Nat → List Nat) (k : Nat)
    (w : (Loc → Val) × (Nat → Option B)) (b : Nat → B) :
    (run (streamSpec c.n c.f c.g fills) k w).1 = (run (specStep c.n c.f c.g) k (w.1, b)).1 := by
  induction k with
  | zero => rfl
  | succ k ih =>
    simp only [run, streamSpec, specStep]
    split
    · simp only [fill]; rw [ih]
    · exact ih

/-- $$\mathrm{run}(\mathrm{streamModel}, k, (s, \bot))_1 = \mathrm{run}(\mathrm{specStep}, k, (s, b))_1$$

**Streamed rests, end to end:** from an empty buffer, for every schedule of fills, the streamed
loop's state after any number of items is the state of the loop as written. -/
theorem stream_state_correct (c : Cfg Loc Val B) (fills : Nat → List Nat) (k : Nat)
    (s : Loc → Val) (b : Nat → B) :
    (run (streamModel c.n c.f c.g fills) k (s, fun _ => none)).1 =
      (run (specStep c.n c.f c.g) k (s, b)).1 := by
  rw [stream_correct c fills k (s, fun _ => none) (fun _ _ _ _ h => nomatch h),
    streamSpec_state]


/-! ## The mutant -/

/-- $$\mathrm{run}(\mathrm{streamModel}, 2, (0, \bot))_1(1) \ne \mathrm{run}(\mathrm{specStep}, 2, (0, b))_1(1)$$

**Streaming needs `indep`.** Two items whose prefix reads location 0. Item 0's rest writes
location 0, which item 1's prefix reads, so `indep` fails; item 1's rest copies its value to
location 1. Item 1's prefix finishes during item 0's turn (`fills 0 = [1]`), before item 0's rest,
so it buffers the old value, and the streamed loop ends differently from the loop as written. -/
theorem stream_needs_indep :
    let f : Nat → (Nat → Nat) → Nat := fun _ s => s 0
    let g : Nat → Nat → (Nat → Nat) → (Nat → Nat) := fun i v s l =>
      if i = 0 then (if l = 0 then 1 else s l) else (if l = 1 then v else s l)
    (run (streamModel 2 f g (fun i => if i = 0 then [1] else [])) 2
        ((fun _ => 0), fun _ => none)).1 1 ≠
      (run (specStep 2 f g) 2 ((fun _ => 0), fun _ => 0)).1 1 := by
  intro f g
  simp [run, streamModel, specStep, fill, f, g]

end PsyncLoop

/-! ## Axiom audit -/

#print axioms PsyncLoop.stream_correct
#print axioms PsyncLoop.stream_state_correct
#print axioms PsyncLoop.stream_needs_indep
