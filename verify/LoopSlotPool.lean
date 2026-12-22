import LoopSlotOrder

/-! Rust's physical slot pool (`src/graph_rt.rs`, `advance`): storage slots are
reused through a free stack, and `Slot.index` names the permanent result index.
Under `FreeOk` every pool step is an abstract `LoopSlots.Step` up to `Rel`.
Wakes, tokens, panics and the iterator's own state are not modelled here. -/
namespace LoopSlotPool

open LoopSlots LoopSlotOrder

variable {X Y : Type}

/-- `slots[s] = none`: the future was cleared; `some (j, x)`: result `j`, input `x`. -/
structure Pool (X Y : Type) where
  results : List (Option Y)
  slots : List (Option (Nat × X))
  free : List Nat

/-- Live slots in physical order. -/
def Pool.abs (p : Pool X Y) : St X Y := ⟨p.results, p.slots.filterMap id⟩

/-- The free stack names distinct cleared slots. -/
structure Pool.FreeOk (p : Pool X Y) : Prop where
  nodup : p.free.Nodup
  cleared : ∀ s ∈ p.free, p.slots[s]? = some none

/-- `reuse`: `free.pop()` is `Some(s)`; `fresh`: it is `None`, so a slot is pushed;
`complete`: write `results[slot.index]`, clear the future, push `s` to `free`. -/
inductive PStep (xs : List X) (f : X → Y) : Pool X Y → Pool X Y → Prop
  | reuse (r : List (Option Y)) (sl : List (Option (Nat × X))) (s : Nat) (fr : List Nat) (x : X)
      (hx : xs[r.length]? = some x) :
      PStep xs f ⟨r, sl, s :: fr⟩ ⟨r ++ [none], sl.set s (some (r.length, x)), fr⟩
  | fresh (r : List (Option Y)) (sl : List (Option (Nat × X))) (x : X)
      (hx : xs[r.length]? = some x) :
      PStep xs f ⟨r, sl, []⟩ ⟨r ++ [none], sl ++ [some (r.length, x)], []⟩
  | complete (r : List (Option Y)) (sl : List (Option (Nat × X))) (fr : List Nat) (s j : Nat)
      (x : X) (hs : sl[s]? = some (some (j, x))) :
      PStep xs f ⟨r, sl, fr⟩ ⟨r.set j (some (f x)), sl.set s none, s :: fr⟩

inductive PSteps (xs : List X) (f : X → Y) : Pool X Y → Pool X Y → Prop
  | refl (p : Pool X Y) : PSteps xs f p p
  | tail {p q r : Pool X Y} : PSteps xs f p q → PStep xs f q r → PSteps xs f p r

theorem Rel.trans {s t u : St X Y} (h : Rel s t) (h' : Rel t u) : Rel s u :=
  ⟨h.results.trans h'.results, h.active.trans h'.active⟩

/-- Filling a cleared slot appends its entry, up to order. -/
theorem fill_perm {α : Type} (e : α) :
    ∀ (sl : List (Option α)) (s : Nat), sl[s]? = some none →
      ((sl.set s (some e)).filterMap id).Perm (sl.filterMap id ++ [e])
  | [], _, h => by simp at h
  | none :: sl, 0, _ => by simpa using (List.perm_append_singleton e (sl.filterMap id)).symm
  | some _ :: _, 0, h => by simp at h
  | none :: sl, s + 1, h => by simpa using fill_perm e sl s (by simpa using h)
  | some c :: sl, s + 1, h => by simpa using (fill_perm e sl s (by simpa using h)).cons c

/-- Clearing a live slot removes exactly its entry. -/
theorem clear_split {α : Type} (e : α) :
    ∀ (sl : List (Option α)) (s : Nat), sl[s]? = some (some e) →
      ∃ a b, sl.filterMap id = a ++ e :: b ∧ (sl.set s none).filterMap id = a ++ b
  | [], _, h => by simp at h
  | o :: sl, 0, h => by
    simp at h; subst h; exact ⟨[], sl.filterMap id, by simp, by simp⟩
  | none :: sl, s + 1, h => by simpa using clear_split e sl s (by simpa using h)
  | some c :: sl, s + 1, h => by
    obtain ⟨a, b, h1, h2⟩ := clear_split e sl s (by simpa using h)
    exact ⟨c :: a, b, by simp [h1], by simp [h2]⟩

/-- One pool step preserves `FreeOk` and is an abstract step up to `Rel`. -/
theorem pstep_sim {xs : List X} {f : X → Y} {p q : Pool X Y}
    (hp : p.FreeOk) (h : PStep xs f p q) :
    q.FreeOk ∧ ∃ v, Step xs f p.abs v ∧ Rel q.abs v := by
  cases h with
  | reuse r sl s fr x hx =>
    have hs := hp.cleared s (by simp)
    have hn := List.nodup_cons.1 hp.nodup
    refine ⟨⟨hn.2, fun t ht => ?_⟩, _, Step.admit _ x hx, rfl, fill_perm _ sl s hs⟩
    have hne : s ≠ t := fun e => hn.1 (e ▸ ht)
    simpa [List.getElem?_set, hne] using hp.cleared t (by simp [ht])
  | fresh r sl x hx =>
    exact ⟨⟨List.nodup_nil, by simp⟩, _, Step.admit _ x hx, ⟨rfl, by simp [Pool.abs]⟩⟩
  | complete r sl fr s j x hs =>
    obtain ⟨a, b, h1, h2⟩ := clear_split _ sl s hs
    have hsf : s ∉ fr := fun m => by simp [hp.cleared s m] at hs
    refine ⟨⟨List.nodup_cons.2 ⟨hsf, hp.nodup⟩, fun t ht => ?_⟩,
      ⟨r.set j (some (f x)), a ++ b⟩, ?_, ⟨rfl, ?_⟩⟩
    · rcases List.mem_cons.1 ht with rfl | ht
      · simp [(List.getElem?_eq_some_iff.1 hs).1]
      · by_cases e : s = t
        · subst e; exact absurd ht hsf
        · simpa [List.getElem?_set, e] using hp.cleared t ht
    · simpa only [Pool.abs, h1] using Step.complete (xs := xs) (f := f) r a b j x
    · simp only [Pool.abs, h2]; exact List.Perm.refl _

/-- A pool run is an abstract run up to `Rel`. -/
theorem psteps_sim {xs : List X} {f : X → Y} {p q : Pool X Y}
    (hp : p.FreeOk) (h : PSteps xs f p q) :
    q.FreeOk ∧ ∃ v, Steps xs f p.abs v ∧ Rel q.abs v := by
  induction h with
  | refl => exact ⟨hp, _, Steps.refl _, rfl, List.Perm.refl _⟩
  | tail _ hs ih =>
    obtain ⟨hq, v, hv, hrel⟩ := ih
    obtain ⟨hr, w, hw, hwrel⟩ := pstep_sim hq hs
    obtain ⟨w', hw', hrel'⟩ := step_transport hrel hw
    exact ⟨hr, w', Steps.tail hv hw', LoopSlotPool.Rel.trans hwrel hrel'⟩

theorem step_len {xs : List X} {f : X → Y} {s u : St X Y} (h : Step xs f s u) :
    u.active.length = s.active.length + 1 ∨ u.active.length + 1 = s.active.length := by
  cases h <;> simp <;> omega

/-- Mutant: a free stack naming a live slot. Reuse overwrites input 0's entry, and
no abstract step from the old state relates to the result. So `FreeOk` is needed. -/
theorem live_reuse_mutant :
    let p : Pool Nat Nat := ⟨[none], [some (0, 5)], [0]⟩
    let q : Pool Nat Nat := ⟨[none, none], [some (1, 6)], []⟩
    ¬ p.FreeOk ∧ PStep [5, 6] id p q ∧ ∀ v, Step [5, 6] id p.abs v → ¬ Rel q.abs v := by
  intro p q
  refine ⟨fun h => by simpa [p] using h.cleared 0 (by simp [p]), PStep.reuse _ _ 0 [] 6 rfl,
    fun v hv hr => ?_⟩
  have hl := hr.active.length_eq
  have e1 : p.abs.active.length = 1 := rfl
  have e2 : q.abs.active.length = 1 := rfl
  rcases step_len hv with h | h <;> omega

/-! ## Discharging `FreeOk` from `advance`

`advance` starts with an empty free stack and pushes `s` only right after
`slot.future.set(None)`, which is `PStep.complete`. So every pool reached from the
empty pool is `FreeOk`, and no caller has to assume it. -/

def Pool.init : Pool X Y := ⟨[], [], []⟩

theorem init_freeOk : (Pool.init : Pool X Y).FreeOk := ⟨List.nodup_nil, by simp [Pool.init]⟩

/-- Every pool run from the empty pool is an abstract run from `St.init` up to `Rel`. -/
theorem run_sim {xs : List X} {f : X → Y} {q : Pool X Y} (h : PSteps xs f Pool.init q) :
    q.FreeOk ∧ ∃ v, Steps xs f St.init v ∧ Rel q.abs v :=
  psteps_sim init_freeOk h

/-- Mutant: pushing `s` without clearing its future breaks `FreeOk`. -/
theorem push_live_mutant : ¬ (⟨[none], [some (0, 5)], [0]⟩ : Pool Nat Nat).FreeOk :=
  fun h => by simpa using h.cleared 0 (by simp)

/-! ## The readiness sweep

`for (s, slot) in slots.iter_mut().enumerate()` skips empty slots and slots whose
`woken` flag is clear, and polls the rest; `ready s` says slot `s` was woken and its
poll returned `Ready`. Skipping is no step; a ready slot is one `complete`. -/

/-- Complete slot `s` if it is live. -/
def Pool.done (f : X → Y) (p : Pool X Y) (s : Nat) : Pool X Y :=
  match p.slots[s]? with
  | some (some (j, x)) => ⟨p.results.set j (some (f x)), p.slots.set s none, s :: p.free⟩
  | _ => p

/-- One pass over slot indices `ss` (Rust: `0..slots.len()` in order). -/
def sweep (f : X → Y) (ready : Nat → Bool) : List Nat → Pool X Y → Pool X Y
  | [], p => p
  | s :: ss, p => sweep f ready ss (if ready s then p.done f s else p)

theorem PSteps.trans {xs : List X} {f : X → Y} {p q r : Pool X Y}
    (h1 : PSteps xs f p q) (h2 : PSteps xs f q r) : PSteps xs f p r := by
  induction h2 with
  | refl => exact h1
  | tail _ h ih => exact PSteps.tail ih h

theorem done_steps {xs : List X} {f : X → Y} (p : Pool X Y) (s : Nat) :
    PSteps xs f p (p.done f s) := by
  obtain ⟨r, sl, fr⟩ := p
  unfold Pool.done
  split
  · next j x h => exact PSteps.tail (PSteps.refl _) (PStep.complete r sl fr s j x h)
  · exact PSteps.refl _

theorem sweep_steps {xs : List X} {f : X → Y} (ready : Nat → Bool) :
    ∀ (ss : List Nat) (p : Pool X Y), PSteps xs f p (sweep f ready ss p)
  | [], p => PSteps.refl p
  | s :: ss, p => by
    refine PSteps.trans ?_ (sweep_steps ready ss _)
    split
    · exact done_steps p s
    · exact PSteps.refl p

/-- A readiness sweep, whatever the woken flags say, keeps `FreeOk` and is an
abstract run up to `Rel`. -/
theorem sweep_sim {xs : List X} {f : X → Y} (ready : Nat → Bool) {p : Pool X Y}
    (hp : p.FreeOk) :
    let q := sweep f ready (List.range p.slots.length) p
    q.FreeOk ∧ ∃ v, Steps xs f p.abs v ∧ Rel q.abs v :=
  psteps_sim hp (sweep_steps ready _ p)

end LoopSlotPool
