import Schedule

/-!
# Early exits under reordering: correctness is a restriction, not a quotient

`Schedule.lean` proves two halves separately: `reorders_correct` (a reordering past independent
statements ends in program order's state) and `replay_correct` (recording every outcome and
replaying the first exit in program order gives sequential execution, in program order). This
file joins them: **the concurrent run, in any order the certificate allows, recording each exit
in its own slot and replaying the first one in program order, has the sequential program's
state and exit.**

In the language of event structures (`ideas/psync.md` §d): the events are the statements; an exit
is a *conflict* (sequential execution never performs the statements after it). The concurrent run
performs a larger configuration than the sequential one: every statement, including those past
the first exit. Correctness is that the observation, *restricted to the locations the program
owns* (everything but the exit slots), equals the sequential configuration's, and that the
replayed exit is the sequential exit. The extra events are allowed because they write nothing
(`SpecSafe`). Mazurkiewicz traces are the conflict-free case: with no exit, the theorem is
`reorders_correct` (`exits_free`).

Premises, each stated as a hypothesis:
* `hslot`, `hclean`, `hnd`: each statement has its own slot, which no statement reads or writes
  except to record its outcome. psync's generated code allocates one fresh slot per statement.
* `hdec`: the slot's encoding loses nothing.
* `hL`: the run ends as the program order of the *recording* statements does. That is what
  `reorders_correct`, `levels_correct` or `check_sound` give, with the slots as places (`x/i`
  in a certificate).
* `hspec` (`SpecSafe`): only reads run past the first exit. `exits_need_specsafe` shows it is
  needed; `#[psync::speculate]` waives it, by the user's promise.

    lake build PsyncVerify
-/

namespace Psync

variable {Loc Val E : Type}

/-- An operation that writes nothing at `l` leaves it alone, along a whole list. -/
theorem runAll_frame (os : List (Op Loc Val)) (l : Loc) (h : ∀ o ∈ os, ¬ o.W l)
    (s : State Loc Val) : runAll os s l = s l := by
  induction os generalizing s with
  | nil => rfl
  | cons o os ih =>
    show runAll os (o.run s) l = s l
    rw [ih (fun o' ho' => h o' (List.mem_cons_of_mem _ ho'))]
    exact o.frame s l (h o List.mem_cons_self)

/-- If no recorded outcome exits, sequential execution with exits is the plain run, and no
`SpecSafe` is needed: nothing ran past an exit because there was none. -/
theorem seqX_of_firstExit_none (xs : List (XOp Loc Val E)) (s : State Loc Val)
    (h : firstExit (outcomes xs s) = none) :
    seqX xs s = (runAll (xs.map XOp.op) s, none) := by
  induction xs generalizing s with
  | nil => rfl
  | cons x xs ih =>
    simp only [outcomes] at h
    cases hx : x.exit s with
    | some e => rw [hx] at h; simp [firstExit] at h
    | none =>
      rw [hx] at h
      simp only [seqX, hx, List.map_cons, runAll]
      exact ih _ h

section
variable (Slot : Loc → Prop)

/-- An operation that never touches a slot maps states that agree off the slots to states that
agree off the slots. -/
theorem op_agree (o : Op Loc Val) (hS : ∀ l, Slot l → ¬ o.R l ∧ ¬ o.W l)
    {s s' : State Loc Val} (h : ∀ l, ¬ Slot l → s l = s' l) :
    ∀ l, ¬ Slot l → o.run s l = o.run s' l := by
  intro l hl
  by_cases hw : o.W l
  · exact o.local_dep s s' (fun l' hr => h l' (fun hs => (hS l' hs).1 hr)) l hw
  · rw [o.frame s l hw, o.frame s' l hw]; exact h l hl

variable [DecidableEq Loc]

/-- The program psync runs: every statement records its outcome in its slot. -/
def recProg (enc : Option E → Val) (xs : List (XOp Loc Val E × Loc)) : List (Op Loc Val) :=
  xs.map fun p => p.1.recording p.2 enc

/-- The outcomes read back from the slots, in program order. -/
def slotsOf (dec : Val → Option E) (t : State Loc Val) (xs : List (XOp Loc Val E × Loc)) :
    List (Option E) :=
  xs.map fun p => dec (t p.2)

/-- The recording program, run from a state that agrees off the slots, agrees off the slots with
the plain program, and its slots hold the plain program's outcomes. -/
theorem recProg_agree (enc : Option E → Val) (dec : Val → Option E) (hdec : ∀ o, dec (enc o) = o)
    (xs : List (XOp Loc Val E × Loc))
    (hslot : ∀ p ∈ xs, Slot p.2)
    (hclean : ∀ p ∈ xs, ∀ l, Slot l → ¬ p.1.op.R l ∧ ¬ p.1.op.W l)
    (hnd : (xs.map Prod.snd).Nodup)
    (s s' : State Loc Val) (h : ∀ l, ¬ Slot l → s l = s' l) :
    (∀ l, ¬ Slot l → runAll (recProg enc xs) s' l = runAll (xs.map fun p => p.1.op) s l) ∧
      slotsOf dec (runAll (recProg enc xs) s') xs = outcomes (xs.map Prod.fst) s := by
  induction xs generalizing s s' with
  | nil => exact ⟨fun l hl => (h l hl).symm, rfl⟩
  | cons p xs ih =>
    obtain ⟨x, k⟩ := p
    have hk : Slot k := hslot _ List.mem_cons_self
    have hx := hclean _ List.mem_cons_self
    simp only [List.map_cons, List.nodup_cons] at hnd
    -- After the head: the plain step from `s`, the recording step from `s'`.
    have hagree : ∀ l, ¬ Slot l → x.op.run s l = (x.recording k enc).run s' l := by
      intro l hl
      have hlk : ¬ l = k := fun e => hl (e ▸ hk)
      show x.op.run s l = (if l = k then _ else x.op.run s' l)
      rw [if_neg hlk]
      exact op_agree Slot x.op hx h l hl
    obtain ⟨ih1, ih2⟩ := ih (fun q hq => hslot q (List.mem_cons_of_mem _ hq))
      (fun q hq => hclean q (List.mem_cons_of_mem _ hq)) hnd.2 _ _ hagree
    refine ⟨fun l hl => ih1 l hl, ?_⟩
    simp only [recProg, List.map_cons, runAll, slotsOf, outcomes] at ih2 ⊢
    refine List.cons_eq_cons.mpr ⟨?_, ih2⟩
    -- The head's slot: no later statement writes it, so it still holds the head's outcome.
    rw [runAll_frame _ k ?_]
    · show dec ((x.recording k enc).run s' k) = x.exit s
      rw [recording_slot, hdec]
      exact (x.exit_dep s s' (fun l hr => h l (fun hs => (hx l hs).1 hr))).symm
    · intro o ho hw
      obtain ⟨q, hq, rfl⟩ := List.mem_map.mp ho
      rcases hw with hw | hw
      · exact (hclean q (List.mem_cons_of_mem _ hq) k hk).2 hw
      · exact hnd.1 (hw ▸ List.mem_map_of_mem hq)

/-- $$[\![ L ]\!](s) = [\![ \mathrm{rec}(xs) ]\!](s) \wedge \mathrm{SpecSafe}(xs, s) \implies
[\![ L ]\!](s)|_{\neg\mathrm{Slot}} = \mathrm{seq}_X(xs, s).1|_{\neg\mathrm{Slot}} \wedge
\mathrm{firstExit}(\mathrm{slots}([\![ L ]\!](s))) = \mathrm{seq}_X(xs, s).2$$

**Exits under reordering.** Any run `L` that ends as the recording program does (a reordering, a
schedule of levels, a certified schedule) has, off the slots, the state of sequential execution
with exits, and replaying its slots in program order gives the sequential exit. -/
theorem exits_restrict (enc : Option E → Val) (dec : Val → Option E) (hdec : ∀ o, dec (enc o) = o)
    (xs : List (XOp Loc Val E × Loc))
    (hslot : ∀ p ∈ xs, Slot p.2)
    (hclean : ∀ p ∈ xs, ∀ l, Slot l → ¬ p.1.op.R l ∧ ¬ p.1.op.W l)
    (hnd : (xs.map Prod.snd).Nodup)
    (L : List (Op Loc Val)) (s : State Loc Val)
    (hL : runAll L s = runAll (recProg enc xs) s)
    (hspec : SpecSafe (xs.map Prod.fst) s) :
    (∀ l, ¬ Slot l → runAll L s l = (seqX (xs.map Prod.fst) s).1 l) ∧
      firstExit (slotsOf dec (runAll L s) xs) = (seqX (xs.map Prod.fst) s).2 := by
  obtain ⟨h1, h2⟩ := recProg_agree Slot enc dec hdec xs hslot hclean hnd s s (fun _ _ => rfl)
  have hr := replay_correct (xs.map Prod.fst) s hspec
  rw [List.map_map] at hr
  rw [← hr, hL, h2]
  exact ⟨fun l hl => h1 l hl, rfl⟩

/-- The same, for any reordering past independent statements (the certificate's `reorderable`). -/
theorem exits_reorders (enc : Option E → Val) (dec : Val → Option E) (hdec : ∀ o, dec (enc o) = o)
    (xs : List (XOp Loc Val E × Loc))
    (hslot : ∀ p ∈ xs, Slot p.2)
    (hclean : ∀ p ∈ xs, ∀ l, Slot l → ¬ p.1.op.R l ∧ ¬ p.1.op.W l)
    (hnd : (xs.map Prod.snd).Nodup)
    {L : List (Op Loc Val)} (hre : Reorders (recProg enc xs) L) (s : State Loc Val)
    (hspec : SpecSafe (xs.map Prod.fst) s) :
    (∀ l, ¬ Slot l → runAll L s l = (seqX (xs.map Prod.fst) s).1 l) ∧
      firstExit (slotsOf dec (runAll L s) xs) = (seqX (xs.map Prod.fst) s).2 :=
  exits_restrict Slot enc dec hdec xs hslot hclean hnd L s (reorders_correct hre s) hspec

/-- And for psync's schedules: levels of chains, each level in any interleaving, whose
concatenation reorders the recording program. -/
theorem exits_levels (enc : Option E → Val) (dec : Val → Option E) (hdec : ∀ o, dec (enc o) = o)
    (xs : List (XOp Loc Val E × Loc))
    (hslot : ∀ p ∈ xs, Slot p.2)
    (hclean : ∀ p ∈ xs, ∀ l, Slot l → ¬ p.1.op.R l ∧ ¬ p.1.op.W l)
    (hnd : (xs.map Prod.snd).Nodup)
    {levels : List (List (List (Op Loc Val)))} {ms : List (List (Op Loc Val))}
    (hruns : Runs levels ms) (hre : Reorders (recProg enc xs) (levels.map List.flatten).flatten)
    (s : State Loc Val) (hspec : SpecSafe (xs.map Prod.fst) s) :
    (∀ l, ¬ Slot l → runAll ms.flatten s l = (seqX (xs.map Prod.fst) s).1 l) ∧
      firstExit (slotsOf dec (runAll ms.flatten s) xs) = (seqX (xs.map Prod.fst) s).2 :=
  exits_restrict Slot enc dec hdec xs hslot hclean hnd _ s
    ((levels_correct hruns s).trans (reorders_correct hre s)) hspec

/-- $$[\![ L ]\!](s) = [\![ \mathrm{rec}(xs) ]\!](s) \wedge
\mathrm{firstExit}(\mathrm{slots}([\![ L ]\!](s))) = \mathrm{none} \implies
[\![ L ]\!](s)|_{\neg\mathrm{Slot}} = \mathrm{seq}_X(xs, s).1|_{\neg\mathrm{Slot}} \wedge
\mathrm{seq}_X(xs, s).2 = \mathrm{none}$$

**Commit when the replay is silent.** No `SpecSafe`: when the replayed slots record no exit, the
concurrent run is sequential execution, and no exit happened there either. This is a speculation
kept only if its guard agrees: commit on `none`, otherwise discard (the caller's slow path, e.g.
`LoopRecover.recover`). `exits_commit_needs_none` shows the premise is needed. -/
theorem exits_commit (enc : Option E → Val) (dec : Val → Option E) (hdec : ∀ o, dec (enc o) = o)
    (xs : List (XOp Loc Val E × Loc))
    (hslot : ∀ p ∈ xs, Slot p.2)
    (hclean : ∀ p ∈ xs, ∀ l, Slot l → ¬ p.1.op.R l ∧ ¬ p.1.op.W l)
    (hnd : (xs.map Prod.snd).Nodup)
    (L : List (Op Loc Val)) (s : State Loc Val)
    (hL : runAll L s = runAll (recProg enc xs) s)
    (hnone : firstExit (slotsOf dec (runAll L s) xs) = none) :
    (∀ l, ¬ Slot l → runAll L s l = (seqX (xs.map Prod.fst) s).1 l) ∧
      (seqX (xs.map Prod.fst) s).2 = none := by
  obtain ⟨h1, h2⟩ := recProg_agree Slot enc dec hdec xs hslot hclean hnd s s (fun _ _ => rfl)
  rw [hL, h2] at hnone
  rw [seqX_of_firstExit_none _ s hnone]
  refine ⟨fun l hl => ?_, rfl⟩
  rw [hL, h1 l hl, List.map_map]
  rfl

end

/-- With no exit, `SpecSafe` holds, so nothing is waived. -/
theorem specSafe_of_noexit (xs : List (XOp Loc Val E)) (h : ∀ x ∈ xs, ∀ s, x.exit s = none)
    (s : State Loc Val) : SpecSafe xs s := by
  induction xs generalizing s with
  | nil => trivial
  | cons x xs ih =>
    simp only [SpecSafe, h x List.mem_cons_self s]
    exact ih (fun y hy => h y (List.mem_cons_of_mem _ hy)) _

/-- With no exit, sequential execution with exits is plain sequential execution. -/
theorem seqX_noexit (xs : List (XOp Loc Val E)) (h : ∀ x ∈ xs, ∀ s, x.exit s = none)
    (s : State Loc Val) : seqX xs s = (runAll (xs.map XOp.op) s, none) := by
  induction xs generalizing s with
  | nil => rfl
  | cons x xs ih =>
    simp only [seqX, h x List.mem_cons_self s, List.map_cons, runAll]
    exact ih (fun y hy => h y (List.mem_cons_of_mem _ hy)) _

/-- $$(\forall x,\ \mathrm{exit}_x = \mathrm{none}) \wedge \mathrm{Reorders}(\mathrm{op}(xs), L) \implies
[\![ L ]\!](s) = \mathrm{seq}_X(xs, s).1$$

**The conflict-free case** is the trace-monoid theorem: with no exit there is no conflict, the
configurations are the whole program, and correctness is `reorders_correct`. -/
theorem exits_free (xs : List (XOp Loc Val E)) (h : ∀ x ∈ xs, ∀ s, x.exit s = none)
    {L : List (Op Loc Val)} (hre : Reorders (xs.map XOp.op) L) (s : State Loc Val) :
    runAll L s = (seqX xs s).1 := by
  rw [seqX_noexit xs h, reorders_correct hre]

/-! ## `SpecSafe` is needed

A statement that always exits, followed by one that writes: sequential execution stops before
the write, the concurrent run has already done it. This is what `#[psync::speculate]` waives. -/

/-- Does nothing. -/
def nop : Op Nat Nat where
  run s := s
  R _ := False
  W _ := False
  frame _ _ _ := rfl
  local_dep _ _ _ _ h := h.elim

/-- Writes 1 at location 0. -/
def set0 : Op Nat Nat where
  run s := fun l => if l = 0 then 1 else s l
  R _ := False
  W l := l = 0
  frame s l h := by simp only [if_neg h]
  local_dep _ _ _ l h := by simp only [if_pos h]

/-- Always exits. -/
def exitNow : XOp Nat Nat Unit where
  op := nop
  exit _ := some ()
  exit_dep _ _ _ := rfl

/-- Never exits. -/
def write0 : XOp Nat Nat Unit where
  op := set0
  exit _ := none
  exit_dep _ _ _ := rfl

/-- $$\neg\,\mathrm{SpecSafe} \wedge [\![ \mathrm{op}(xs) ]\!](0)(0) \ne \mathrm{seq}_X(xs, 0).1(0)$$ -/
theorem exits_need_specsafe :
    ¬ SpecSafe [exitNow, write0] (fun _ => 0) ∧
      runAll [exitNow.op, write0.op] (fun _ => 0) 0 ≠ (seqX [exitNow, write0] (fun _ => 0)).1 0 := by
  refine ⟨?_, ?_⟩
  · intro h
    simp only [SpecSafe, exitNow] at h
    exact h write0 List.mem_cons_self 0 rfl
  · simp [runAll, seqX, exitNow, write0, nop, set0]

/-- The mutant for `exits_commit`: drop the silent-replay premise. Here the replay records an
exit, and committing the concurrent run gives a state sequential execution never reaches. -/
theorem exits_commit_needs_none :
    firstExit (outcomes [exitNow, write0] (fun _ => 0)) = some () ∧
      runAll [exitNow.op, write0.op] (fun _ => 0) 0 ≠ (seqX [exitNow, write0] (fun _ => 0)).1 0 :=
  ⟨rfl, exits_need_specsafe.2⟩

/-- Exit encoding for the slot-level mutant: `none` ↦ 0, an exit ↦ 1. -/
def encU : Option Unit → Nat | none => 0 | some _ => 1

/-- Its decoder. -/
def decU : Nat → Option Unit | 0 => none | _ => some ()

/-- `exitNow` recording at slot 1, then `write0` at slot 2; slots are `1 ≤ l`. -/
def mutXs : List (XOp Nat Nat Unit × Nat) := [(exitNow, 1), (write0, 2)]

/-- The slot-level mutant for `exits_commit`: every premise but `hnone` holds, with
`L = recProg encU mutXs` (so `hL` is `rfl`); the replay records an exit, and the conclusion
fails at the non-slot location 0. -/
theorem exits_commit_needs_none_slots :
    (∀ o, decU (encU o) = o) ∧ (∀ p ∈ mutXs, 1 ≤ p.2) ∧
      (∀ p ∈ mutXs, ∀ l, 1 ≤ l → ¬ p.1.op.R l ∧ ¬ p.1.op.W l) ∧ (mutXs.map Prod.snd).Nodup ∧
      firstExit (slotsOf decU (runAll (recProg encU mutXs) (fun _ => 0)) mutXs) = some () ∧
      runAll (recProg encU mutXs) (fun _ => 0) 0 ≠
        (seqX (mutXs.map Prod.fst) (fun _ => 0)).1 0 := by
  refine ⟨fun o => by cases o <;> rfl, by decide, ?_, by decide, rfl, ?_⟩
  · intro p hp l hl
    simp only [mutXs, List.mem_cons, List.mem_nil_iff, or_false] at hp
    rcases hp with rfl | rfl <;> simp [exitNow, write0, nop, set0] <;> omega
  · simp [runAll, recProg, seqX, XOp.recording, mutXs, exitNow, write0, nop, set0]

end Psync

#print axioms Psync.exits_commit
#print axioms Psync.exits_commit_needs_none
#print axioms Psync.exits_commit_needs_none_slots
