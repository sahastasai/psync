import LoopVersion

/-!
# A write counter as the stamp: no read-set analysis (P3, discharges `LoopVersion`'s `Covers`)

`LoopVersion` keeps a prefetch iff its stamp `σ s` is unchanged, and needs `Covers σ f`: equal
stamps ⇒ equal prefixes, a read-set analysis. Here the stamp is a **write counter** `v` carried in
the world (a seqlock's sequence number). A prefetch records `v`; the guard keeps it iff `v` is
unchanged at use. Every step reports `dirty`, and the counter is bumped on dirty steps.

* `Clean g d`: a step reported clean writes nothing. This is the emitter's obligation, and it is
  local to each write site; it does not mention what any prefix reads.
* `CInv f w`: every buffered stamp is `≤ v`, and a stamp equal to `v` holds the prefix's value now.
* `cstep_inv`: one counter-guarded step keeps `CInv` and its state equals the loop as written.
* `counter_prefetch_correct`: from `CInv` (for instance a buffer prefetched at the start state,
  `prefetch_inv`), the counter-guarded run's state = the loop as written. No `Covers`, no `indep`.
* `never_bump_breaks` (mutant): a counter never bumped (`Clean` false) keeps a stale prefetch;
  `always_bump_ok`: bumping on every step agrees with the spec.

Cost: a dirty step invalidates every outstanding prefetch, so precision depends on `dirty`.
Scope: a model; the emitted Rust is P5 (`gen_ok`), OPEN.
-/

namespace PsyncLoop

variable {Loc Val B : Type}

/-- The loop as written, on the state alone. -/
def sstep (n : Nat) (f : Nat → (Loc → Val) → B) (g : Nat → B → (Loc → Val) → (Loc → Val))
    (i : Nat) (s : Loc → Val) : Loc → Val :=
  if i < n then g i (f i s) s else s

/-- World `(state, counter, buffer of (value, stamp))`. Keep the prefetch iff the counter is
unchanged; bump the counter iff the step reports itself dirty. -/
def cstep (n : Nat) (f : Nat → (Loc → Val) → B) (g : Nat → B → (Loc → Val) → (Loc → Val))
    (d : Nat → B → (Loc → Val) → Bool) (i : Nat) (w : (Loc → Val) × Nat × (Nat → B × Nat)) :
    (Loc → Val) × Nat × (Nat → B × Nat) :=
  if i < n then
    let b := if (w.2.2 i).2 = w.2.1 then (w.2.2 i).1 else f i w.1
    (g i b w.1, if d i b w.1 then w.2.1 + 1 else w.2.1, w.2.2)
  else w

def Clean (g : Nat → B → (Loc → Val) → (Loc → Val)) (d : Nat → B → (Loc → Val) → Bool) : Prop :=
  ∀ i b s, d i b s = false → g i b s = s

def CInv (f : Nat → (Loc → Val) → B) (w : (Loc → Val) × Nat × (Nat → B × Nat)) : Prop :=
  ∀ i, (w.2.2 i).2 ≤ w.2.1 ∧ ((w.2.2 i).2 = w.2.1 → (w.2.2 i).1 = f i w.1)

theorem prefetch_inv (f : Nat → (Loc → Val) → B) (s : Loc → Val) (v : Nat) :
    CInv f (s, v, fun i => (f i s, v)) :=
  fun _ => ⟨Nat.le_refl _, fun _ => rfl⟩

theorem cstep_inv (n : Nat) (f : Nat → (Loc → Val) → B) (g : Nat → B → (Loc → Val) → (Loc → Val))
    (d : Nat → B → (Loc → Val) → Bool) (hc : Clean g d) (i : Nat)
    (w : (Loc → Val) × Nat × (Nat → B × Nat)) (h : CInv f w) :
    CInv f (cstep n f g d i w) ∧ (cstep n f g d i w).1 = sstep n f g i w.1 := by
  obtain ⟨s, v, buf⟩ := w
  have hb : (if (buf i).2 = v then (buf i).1 else f i s) = f i s := by
    split
    · exact (h i).2 ‹_›
    · rfl
  simp only [cstep, sstep]
  split
  · simp only [hb]
    refine And.intro ?_ (by first | rfl | trivial)
    cases hd : d i (f i s) s
    · have e := hc i (f i s) s hd
      simp only [Bool.false_eq_true, if_false, e]
      exact h
    · simp only [if_true]
      intro j
      exact ⟨Nat.le_succ_of_le (h j).1, fun e => absurd e (Nat.ne_of_lt (Nat.lt_succ_of_le (h j).1))⟩
  · exact ⟨h, rfl⟩

/-- $$\mathrm{Clean}(g,d) \land \mathrm{CInv}(w) \Rightarrow
\mathrm{run}(\mathrm{counter}, k, w).\mathrm{state} = \mathrm{run}(\mathrm{spec}, k, w.\mathrm{state})$$ -/
theorem counter_prefetch_correct (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (d : Nat → B → (Loc → Val) → Bool) (hc : Clean g d)
    (k : Nat) (w : (Loc → Val) × Nat × (Nat → B × Nat)) (h : CInv f w) :
    (run (cstep n f g d) k w).1 = run (sstep n f g) k w.1 ∧ CInv f (run (cstep n f g d) k w) := by
  induction k with
  | zero => exact ⟨rfl, h⟩
  | succ k ih =>
    have ⟨hi, he⟩ := cstep_inv n f g d hc k _ ih.2
    exact ⟨by simp only [run]; rw [he, ih.1], hi⟩

/-! ## The mutant: a counter that is never bumped

Same loop as `LoopVersion`'s mutant: state `Bool → Nat`, every item reads `s true` and writes
`s true + 1`. Both items are prefetched at the start state `0` with counter `0`. -/

def cw : (Bool → Nat) × Nat × (Nat → Nat × Nat) := (fun _ => 0, 0, fun i => (mf i (fun _ => 0), 0))

/-- Never bumped: `Clean` fails (the step writes), and item 1 keeps item 0's stale prefetch. -/
theorem never_bump_breaks :
    (run (cstep 2 mf mg fun _ _ _ => false) 2 cw).1 true = 1 ∧ (run (sstep 2 mf mg) 2 cw.1) true = 2 := by
  decide

/-- Bumped on every step: `Clean` holds trivially and the theorem gives the spec's answer. -/
theorem always_bump_ok : (run (cstep 2 mf mg fun _ _ _ => true) 2 cw).1 true = 2 := by
  rw [(counter_prefetch_correct 2 mf mg (fun _ _ _ => true) (fun _ _ _ e => Bool.noConfusion e) 2 cw
    (prefetch_inv mf (fun _ => 0) 0)).1]
  decide

/-! ## Precision: the exact dirty flag

`dirty` decides precision: each bump discards every outstanding prefetch. The exact flag reports a
step dirty iff it changes the state. It is `Clean`, and it is the **least** `Clean` flag: any clean
flag reports dirty at least wherever the exact one does. So it bumps the counter least often among
the flags `counter_prefetch_correct` accepts. -/

/-- Dirty iff the step changes the state. -/
def exactDirty [DecidableEq (Loc → Val)] (g : Nat → B → (Loc → Val) → (Loc → Val)) :
    Nat → B → (Loc → Val) → Bool :=
  fun i b s => decide (g i b s ≠ s)

theorem exactDirty_clean [DecidableEq (Loc → Val)] (g : Nat → B → (Loc → Val) → (Loc → Val)) :
    Clean g (exactDirty g) := by
  intro i b s h
  simpa [exactDirty] using h

/-- Every clean flag is dirty wherever the exact flag is: `exactDirty` is the least clean flag. -/
theorem exactDirty_least [DecidableEq (Loc → Val)] (g : Nat → B → (Loc → Val) → (Loc → Val))
    (d : Nat → B → (Loc → Val) → Bool) (hc : Clean g d) (i : Nat) (b : B) (s : Loc → Val)
    (h : exactDirty g i b s = true) : d i b s = true := by
  cases hd : d i b s
  · simp [exactDirty, hc i b s hd] at h
  · rfl

/-- With the exact flag the counter-guarded run equals the loop as written, with no premise left. -/
theorem exact_prefetch_correct [DecidableEq (Loc → Val)] (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (k : Nat) (w : (Loc → Val) × Nat × (Nat → B × Nat))
    (h : CInv f w) : (run (cstep n f g (exactDirty g)) k w).1 = run (sstep n f g) k w.1 :=
  (counter_prefetch_correct n f g _ (exactDirty_clean g) k w h).1

/-- One re-read exactly when an active iteration rejects its buffered stamp. -/
def reread (n i : Nat) (w : (Loc → Val) × Nat × (Nat → B × Nat)) : Nat :=
  if i < n ∧ (w.2.2 i).2 ≠ w.2.1 then 1 else 0

/-- Count re-reads on the actual counter-guarded trajectory. -/
def rereads (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val))
    (d : Nat → B → (Loc → Val) → Bool) : Nat →
    ((Loc → Val) × Nat × (Nat → B × Nat)) → Nat
  | 0, _ => 0
  | k + 1, w => rereads n f g d k w + reread n k (run (cstep n f g d) k w)

/-- Older valid stamps rejected at a smaller counter are also rejected at a larger one. -/
theorem reread_mono (n i : Nat) (s₁ s₂ : Loc → Val) (v₁ v₂ : Nat)
    (buf : Nat → B × Nat) (hv : v₁ ≤ v₂) (hb : (buf i).2 ≤ v₁) :
    reread n i (s₁, v₁, buf) ≤ reread n i (s₂, v₂, buf) := by
  simp only [reread]
  split
  · rename_i h
    have hn : (buf i).2 ≠ v₂ := by omega
    simp [h.1, hn]
  · exact Nat.zero_le _

/-- With valid prefetches, both flags feed the same current prefix to the body. -/
theorem cstep_counter_mono (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val))
    (d₁ d₂ : Nat → B → (Loc → Val) → Bool)
    (hd : ∀ i b s, d₁ i b s = true → d₂ i b s = true)
    (i : Nat) (s : Loc → Val) (v₁ v₂ : Nat) (buf : Nat → B × Nat)
    (h₁ : CInv f (s, v₁, buf)) (h₂ : CInv f (s, v₂, buf)) (hv : v₁ ≤ v₂) :
    (cstep n f g d₁ i (s, v₁, buf)).2.1 ≤
      (cstep n f g d₂ i (s, v₂, buf)).2.1 := by
  have val₁ : (if (buf i).2 = v₁ then (buf i).1 else f i s) = f i s := by
    split
    · exact (h₁ i).2 ‹_›
    · rfl
  have val₂ : (if (buf i).2 = v₂ then (buf i).1 else f i s) = f i s := by
    split
    · exact (h₂ i).2 ‹_›
    · rfl
  simp only [cstep]
  split
  · simp only [val₁, val₂]
    cases e₁ : d₁ i (f i s) s <;> cases e₂ : d₂ i (f i s) s <;> simp_all
    exact Nat.le_trans hv (Nat.le_succ _)
  · exact hv

end PsyncLoop

#print axioms PsyncLoop.counter_prefetch_correct
#print axioms PsyncLoop.never_bump_breaks
#print axioms PsyncLoop.always_bump_ok
#print axioms PsyncLoop.exactDirty_least
#print axioms PsyncLoop.exact_prefetch_correct

#print axioms PsyncLoop.reread_mono
#print axioms PsyncLoop.cstep_counter_mono
