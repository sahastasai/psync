import LoopPipe

/-!
# The depth-d loop pipeline (#1569)

Generalises `LoopPipe` (depth one) to a window of `d` issued reads: iteration `i` issues
`read (i+d)` on the current state, then runs `body i` with the value read `d` iterations
earlier. A prologue fills the first `d` buffer slots.

* Premise `win`: `W i ∩ R j = ∅` for `i < j ≤ i + d`. A body may not write what any read
  already in flight (or issued in the same step) depends on. `d = 1` is the BRIEF's adjacent
  premise; `d ≥ n` is psync's all-at-entry `Cfg.indep`.
* `Inv i`: every slot in the window, `i ≤ j < i + d` with `j < n`, holds `f j s`.
* `keep` uses `Inv i`: slots `i+1 … i+d-1` were read earlier and stay valid by `win`; slot
  `i+d` is read now and stays valid through `body i` by `win` at `j = i + d`.
* `depth_one`: at `d = 1` the step is `LoopPipe.pipeStep`, unchanged.
* Mutant `depth_needs_win`: LoopAdjacent's items at `d = 2`. The adjacent premise holds, the
  window clash `W 0 ∩ R 2` does not, and the runs differ.
* Same limits as `LoopPipe`: the issue reads past the loop (`f (i+d)` with `i+d ≥ n`), harmless
  only because `f` is pure and total; `gen_ok` is `rfl` (open P5 seam).
-/

namespace PsyncLoop.Depth
open PsyncLoop PsyncLoop.Pipe

/-- A loop accepted for a depth-`d` pipeline: items up to `d` apart are checked. -/
structure DCfg (Loc Val B : Type) where
  d : Nat
  hd : 0 < d
  n : Nat
  f : Nat → (Loc → Val) → B
  R : Nat → Loc → Prop
  f_dep : ∀ i s s', (∀ l, R i l → s l = s' l) → f i s = f i s'
  g : Nat → B → (Loc → Val) → (Loc → Val)
  W : Nat → Loc → Prop
  g_frame : ∀ i v s l, ¬ W i l → g i v s l = s l
  win : ∀ i j, i < j → j ≤ i + d → j < n → ∀ l, W i l → ¬ R j l

variable {Loc Val B : Type}

/-- Depth `d`: issue the read `d` items ahead, then run the rest with the buffered value. -/
def depthStep (d n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (i : Nat) (w : (Loc → Val) × (Nat → B)) :
    (Loc → Val) × (Nat → B) :=
  if i < n then (g i (w.2 i) w.1, upd w.2 (i + d) (f (i + d) w.1)) else w

/-- The loop as written, with the same ghost buffer write. -/
def depthSpec (d n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (i : Nat) (w : (Loc → Val) × (Nat → B)) :
    (Loc → Val) × (Nat → B) :=
  if i < n then (g i (f i w.1) w.1, upd w.2 (i + d) (f (i + d) w.1)) else w

/-- At depth one the step is LoopPipe's. -/
theorem depth_one (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) : depthStep 1 n f g = pipeStep n f g := rfl

/-- A slot inside the window keeps its value across a body that `win` keeps away from it. -/
theorem slot_frame (c : DCfg Loc Val B) (i j : Nat) (v : B) (s : Loc → Val)
    (hij : i < j) (hjd : j ≤ i + c.d) (hj : j < c.n) : c.f j (c.g i v s) = c.f j s :=
  c.f_dep j _ _ fun l hr => c.g_frame i v s l fun hw => c.win i j hij hjd hj l hw hr

/-- The depth-`d` lane. -/
def depthLane (Loc Val B : Type) : LaneInv where
  Config := DCfg Loc Val B
  World _ := (Loc → Val) × (Nat → B)
  spec c := depthSpec c.d c.n c.f c.g
  model c := depthStep c.d c.n c.f c.g
  impl c := depthStep c.d c.n c.f c.g
  Init c w := ∀ j, j < c.d → j < c.n → w.2 j = c.f j w.1
  Inv c i w := ∀ j, i ≤ j → j < i + c.d → j < c.n → w.2 j = c.f j w.1
  init_inv _ _ h j _ hj := h j (by omega)
  keep c i w h j h1 h2 hn := by
    have hi : i < c.n := by omega
    show (depthSpec c.d c.n c.f c.g i w).2 j = c.f j (depthSpec c.d c.n c.f c.g i w).1
    unfold depthSpec
    rw [if_pos hi]
    show upd w.2 (i + c.d) (c.f (i + c.d) w.1) j = c.f j (c.g i (c.f i w.1) w.1)
    rw [slot_frame c i j _ _ (by omega) (by omega) hn]
    unfold upd
    split
    · rename_i e; subst e; rfl
    · exact h j (by omega) (by omega) hn
  step_ok c i w h := by
    simp only [depthSpec, depthStep]
    split
    · rename_i hi; rw [h i (Nat.le_refl i) (by have := c.hd; omega) hi]
    · rfl
  gen_ok _ _ _ _ := rfl

/-- The ghost buffer never reaches the state. -/
theorem depthSpec_fst (d n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (b : Nat → B) (k : Nat)
    (w : (Loc → Val) × (Nat → B)) :
    (run (depthSpec d n f g) k w).1 = (run (specStep n f g) k (w.1, b)).1 := by
  induction k with
  | zero => rfl
  | succ k ih =>
    show (depthSpec d n f g k (run (depthSpec d n f g) k w)).1 =
      (specStep n f g k (run (specStep n f g) k (w.1, b))).1
    generalize run (depthSpec d n f g) k w = x at ih ⊢
    generalize run (specStep n f g) k (w.1, b) = y at ih ⊢
    unfold depthSpec specStep
    split
    · dsimp only; rw [ih]
    · exact ih

/-- $$(\forall j < \min(d, n),\ b_j = f_j(s)) \implies
\mathrm{run}(\mathrm{pipe}^d_c, k, (s, b)).1 = \mathrm{run}(\mathrm{loop}_c, k, (s, b')).1$$

**Depth d.** From a prologue that reads the first `d` items, the depth-`d` pipelined loop's
state is the loop's state, for every loop whose items up to `d` apart are independent. -/
theorem depth_correct (c : DCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B))
    (b : Nat → B) (h : ∀ j, j < c.d → j < c.n → w.2 j = c.f j w.1) :
    (run (depthStep c.d c.n c.f c.g) k w).1 = (run (specStep c.n c.f c.g) k (w.1, b)).1 := by
  have e : run (depthStep c.d c.n c.f c.g) k w = run (depthSpec c.d c.n c.f c.g) k w :=
    family_inv (depthLane Loc Val B) c k w h
  rw [e]
  exact depthSpec_fst c.d c.n c.f c.g b k w

/-! ## Checks -/

/-- Every depth-one `PCfg` is a `DCfg` with `d = 1`: the window premise is the adjacent one. -/
def ofPipe (c : PCfg Loc Val B) : DCfg Loc Val B where
  d := 1
  hd := Nat.one_pos
  n := c.n
  f := c.f
  R := c.R
  f_dep := c.f_dep
  g := c.g
  W := c.W
  g_frame := c.g_frame
  win i j h1 h2 hj := by
    have e : j = i + 1 := by omega
    subst e; exact c.adj i hj

open PsyncLoop.Adjacent in
/-- The mutant: LoopAdjacent's items at depth two. The adjacent premise holds, the window
premise fails (item 0 writes what item 2, two ahead, reads), the prologue holds, and the
depth-two run differs from the loop at location 3. -/
theorem depth_needs_win :
    (∀ i l, i + 1 < 3 → aW i l → ¬ aR (i + 1) l) ∧
      ¬ (∀ i j, i < j → j ≤ i + 2 → j < 3 → ∀ l, aW i l → ¬ aR j l) ∧
      (∀ j, j < 2 → j < 3 → (fun _ => 0 : Nat → Nat) j = af j (fun _ => 0)) ∧
      (run (depthStep 2 3 af ag) 3 ((fun _ => 0), fun _ => 0)).1 3 ≠
        (run (specStep 3 af ag) 3 ((fun _ => 0), fun _ => 0)).1 3 := by
  refine ⟨?_, ?_, fun j _ _ => by simp [af], ?_⟩
  · rintro i l _ (⟨_, _⟩ | _) ⟨_, _⟩ <;> omega
  · intro h; exact h 0 2 (by omega) (by omega) (by omega) 0 (Or.inl ⟨rfl, rfl⟩) ⟨rfl, rfl⟩
  · simp [run, depthStep, specStep, af, ag, upd]

end PsyncLoop.Depth

#print axioms PsyncLoop.Depth.depth_correct
#print axioms PsyncLoop.Depth.depth_one
#print axioms PsyncLoop.Depth.depth_needs_win
