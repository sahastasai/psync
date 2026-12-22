import CharonReplayOwEq
import LoopReplay
import Exits

/-!
# `replay_ow` is `LoopReplay.replay_eq`'s synchronous replay

Slot `k`'s prefix is `slotTo d k`: it reads `val[k]` (place `(2, [k])`) and writes `(d k, [])`.
With `d k = 3 + k` the write sets are pairwise disjoint, so `replay_eq` says the replayed states
`u` end at `runAll (upTo slot 3) m`, and `replay_all_ok` says the generated `body1` leaves exactly
those values at `s_0, s_1, s_2`. Aiming every slot at `s_0` (`d k = 3`, the `allOnS0` mutant of
`CharonReplayOwEq`) breaks the independence hypothesis.
-/

namespace PsyncCharon.Replay_ow
open PsyncFootprint

/-- Slot `k`'s prefix: copy `val[k]` into `(d k, [])`. -/
def slotTo (d : Nat → Nat) (k : Nat) : Psync.Op Pl Int where
  run s l := if l = (d k, []) then s (2, [k]) else s l
  R l := l = (2, [k])
  W l := l = (d k, [])
  frame _ _ h := if_neg h
  local_dep _ _ h _ hW := by simp only [if_pos hW]; exact h _ rfl

abbrev slot := slotTo (3 + ·)

/-- `seqX` executes even an exiting op: a failed guard must suppress the copy. -/
def guardedSlot (k : Nat) : Psync.XOp Pl Int Int where
  op := {
    run := fun s => if s (1, [k]) = 0 then s else (slot k).run s
    R := fun l => l = (1, [k]) ∨ l = (2, [k]) ∨ (slot k).W l
    W := (slot k).W
    frame := by
      intro s l h
      by_cases hz : s (1, [k]) = 0
      · simp [hz]
      · simp [hz, (slot k).frame s l h]
    local_dep := by
      intro s t h l hw
      have hok := h (1, [k]) (Or.inl rfl)
      simp only [hok]
      split
      · exact h l (Or.inr (Or.inr hw))
      · exact (slot k).local_dep s t (fun l hl => h l (Or.inr (Or.inl hl))) l hw }
  exit s := if s (1, [k]) = 0 then some (s (2, [k])) else none
  exit_dep := by
    intro s t h
    rw [h (1, [k]) (Or.inl rfl), h (2, [k]) (Or.inr (Or.inl rfl))]

/-- A failing guard exits with its payload and commits no copy, including at the exit. -/
theorem guardedSlot_zero (m : Mem) (k : Nat) (hz : m (1, [k]) = 0) :
    Psync.seqX [guardedSlot k] m = (m, some (m (2, [k]))) := by
  simp [Psync.seqX, guardedSlot, hz]

/-- A successful guard commits precisely its slot copy and continues. -/
theorem guardedSlot_nonzero (m : Mem) (k : Nat) (hz : m (1, [k]) ≠ 0) :
    Psync.seqX [guardedSlot k] m = ((slot k).run m, none) := by
  simp [Psync.seqX, guardedSlot, hz]

/-- The guarded slots `0, …, n-1` in program order. -/
def guardedUpTo : Nat → List (Psync.XOp Pl Int Int)
  | 0 => []
  | n + 1 => guardedUpTo n ++ [guardedSlot n]

/-- Slots write only `s_k = (3 + k, [])`, so the guards `ok` and payloads `val` stay the snapshot's. -/
theorem upTo_frame (m : Mem) (n : Nat) (l : Pl) (hl : l.1 < 3) :
    Psync.runAll (Psync.upTo slot n) m l = m l := by
  induction n with
  | zero => rfl
  | succ n ih =>
    simp only [Psync.upTo, Psync.runAll_append, Psync.runAll, slotTo]
    rw [if_neg fun h => by subst h; exact absurd (show 3 + n < 3 from hl) (by omega)]
    exact ih

/-- Passing guards commit the plain replay prefix and do not exit. -/
theorem guardedUpTo_pass (m : Mem) (n : Nat) (hok : ∀ i, i < n → m (1, [i]) ≠ 0) :
    Psync.seqX (guardedUpTo n) m = (Psync.runAll (Psync.upTo slot n) m, none) := by
  induction n with
  | zero => rfl
  | succ n ih =>
    rw [guardedUpTo, Psync.seqX_append_none (ih fun i hi => hok i (by omega)),
      guardedSlot_nonzero _ _ (by rw [upTo_frame m n _ (by simp)]; exact hok n (by omega)),
      Psync.upTo, Psync.runAll_append]
    rfl

/-- $$(\forall i < j,\ ok_i \ne 0) \land ok_j = 0 \land j < n \implies
\mathrm{seq}_X(\mathrm{guarded}_{0..n})(m) = ([\![ \mathrm{slot}_0, \dots, \mathrm{slot}_{j-1} ]\!](m),\ \mathrm{some}\ val_j)$$

For any slot count: the first failing guard commits exactly the earlier copies and none at exit. -/
theorem guardedUpTo_prefix (m : Mem) (j n : Nat) (hj : j < n)
    (hok : ∀ i, i < j → m (1, [i]) ≠ 0) (hz : m (1, [j]) = 0) :
    Psync.seqX (guardedUpTo n) m = (Psync.runAll (Psync.upTo slot j) m, some (m (2, [j]))) := by
  induction n with
  | zero => omega
  | succ n ih =>
    rw [guardedUpTo]
    rcases Nat.lt_succ_iff_lt_or_eq.mp hj with h | rfl
    · exact Psync.seqX_append_some (ih h)
    · rw [Psync.seqX_append_none (guardedUpTo_pass m j hok), guardedSlot_zero _ _
        (by rw [upTo_frame m j _ (by simp)]; exact hz), upTo_frame m j _ (by simp)]

/-- The three-slot instance used by `replay_ow_seqX`. -/
theorem guardedReplay_prefix (m : Mem) (j : Nat) (hj : j < 3)
    (hok : ∀ i, i < j → m (1, [i]) ≠ 0) (hz : m (1, [j]) = 0) :
    Psync.seqX [guardedSlot 0, guardedSlot 1, guardedSlot 2] m =
      (Psync.runAll (Psync.upTo slot j) m, some (m (2, [j]))) :=
  guardedUpTo_prefix m j 3 hj hok hz

/-! ## Mutant: an unguarded copy at the exit breaks the prefix

`unguardedSlot` has the same exit but always copies, so the exiting slot's write is committed.
Witness: `ok_0 = 0`, `val_0 = 1`, `s_0 = 0`. -/
def unguardedSlot (k : Nat) : Psync.XOp Pl Int Int where
  op := {
    run := (slot k).run
    R := fun l => l = (1, [k]) ∨ l = (2, [k])
    W := (slot k).W
    frame := (slot k).frame
    local_dep := fun s t h l hw => (slot k).local_dep s t (fun l hl => h l (Or.inr hl)) l hw }
  exit s := if s (1, [k]) = 0 then some (s (2, [k])) else none
  exit_dep := by
    intro s t h
    rw [h (1, [k]) (Or.inl rfl), h (2, [k]) (Or.inr rfl)]

theorem unguarded_not_prefix : ∃ m : Mem, m (1, [0]) = 0 ∧
    Psync.seqX [unguardedSlot 0, unguardedSlot 1, unguardedSlot 2] m ≠
      (Psync.runAll (Psync.upTo slot 0) m, some (m (2, [0]))) := by
  let m : Mem := fun l => if l = (2, [0]) then 1 else 0
  refine ⟨m, by simp [m], fun h => ?_⟩
  have := congrArg (fun p => p.1 (3, [])) h
  simp [m, Psync.seqX, unguardedSlot, slotTo, Psync.upTo, Psync.runAll] at this

/-- After `j` replay steps, `s_i = val_i` for `i < j`; every other place is the snapshot's. -/
def u (m : Mem) (j : Nat) : Mem := fun l =>
  if l.2 = [] ∧ 3 ≤ l.1 ∧ l.1 < 3 + j then m (2, [l.1 - 3]) else m l

theorem slot_indep (i j : Nat) (hij : i < j) : Psync.Independent (slot i) (slot j) := by
  refine ⟨fun l h => ?_, fun l h => ?_⟩ <;> subst h <;> simp [slotTo] <;> omega

theorem slot_overlay (m : Mem) (k : Nat) :
    PsyncLoop.Overlay (slot k) ((slot k).run m) (u m k) (u m (k + 1)) := by
  refine ⟨fun l hW => ?_, fun ⟨a, b⟩ hW => ?_⟩
  · subst hW; simp [slotTo, u]
  · simp only [u]
    by_cases h1 : b = [] ∧ 3 ≤ a ∧ a < 3 + (k + 1)
    · by_cases h2 : b = [] ∧ 3 ≤ a ∧ a < 3 + k
      · rw [if_pos h1, if_pos h2]
      · obtain ⟨rfl, h3, h4⟩ := h1
        have : a = 3 + k := Nat.le_antisymm (by omega) (Nat.le_of_not_lt fun h => h2 ⟨rfl, h3, h⟩)
        exact absurd (show (a, []) = (3 + k, []) by rw [this]) hW
    · rw [if_neg h1, if_neg fun h2 => h1 ⟨h2.1, h2.2.1, by omega⟩]

/-- $$\forall k,\ ok_k \ne 0 \implies \mathrm{body1}(m)(s_k) = [\![ \mathrm{slot}_0, \mathrm{slot}_1, \mathrm{slot}_2 ]\!](m)(s_k)$$

The generated loop's slot places are the in-order run of the prefixes. -/
theorem replay_ow_runAll (m : Mem) (h0 : m (1, [0]) ≠ 0) (h1 : m (1, [1]) ≠ 0)
    (h2 : m (1, [2]) ≠ 0) (k : Nat) (hk : k < 3) :
    exec prog.body 100 body1 m (3 + k, []) = Psync.runAll (Psync.upTo slot 3) m (3 + k, []) := by
  have hr := PsyncLoop.replay_eq slot 3 (fun i j hij _ => slot_indep i j hij) m (u m)
    (funext fun l => if_neg fun h => by have := h.2; omega) (fun k _ => slot_overlay m k) 3 (Nat.le_refl 3)
  rw [← hr]
  have ⟨e0, e1, e2, _⟩ := replay_all_ok m h0 h1 h2
  match k, hk with
  | 0, _ | 1, _ | 2, _ => simp [u, e0, e1, e2]
  | _ + 3, h => exact absurd h (by omega)

/-- $$(\forall i < j,\ ok_i \ne 0) \land ok_j = 0 \implies \mathrm{body1}(m)(s_k) = [\![ \mathrm{slot}_0, \dots, \mathrm{slot}_{j-1} ]\!](m)(s_k),\ err' = val_j,\ ret = 1$$

The first `Err` slot is the loop's exit: the generated loop commits exactly the replay prefix
before it, and none of the prefixes after it. -/
theorem replay_ow_exit (m : Mem) (j : Nat) (hj : j < 3) (hok : ∀ i, i < j → m (1, [i]) ≠ 0)
    (hz : m (1, [j]) = 0) (k : Nat) (hk : k < 3) :
    exec prog.body 100 body1 m (3 + k, []) = Psync.runAll (Psync.upTo slot j) m (3 + k, []) ∧
      exec prog.body 100 body1 m (6, []) = m (2, [j]) ∧ exec prog.body 100 body1 m (0, []) = 1 := by
  rw [← PsyncLoop.replay_eq slot 3 (fun i j hij _ => slot_indep i j hij) m (u m)
    (funext fun l => if_neg fun h => by have := h.2; omega) (fun k _ => slot_overlay m k) j (by omega)]
  match j, hj with
  | 0, _ =>
    have ⟨e0, e1, e2, e6, er⟩ := replay_err0 m hz
    match k, hk with
    | 0, _ | 1, _ | 2, _ => simp [u, e0, e1, e2, e6, er]
  | 1, _ =>
    have ⟨e0, e1, e2, e6, er⟩ := replay_err1 m (hok 0 (by omega)) hz
    match k, hk with
    | 0, _ | 1, _ | 2, _ => simp [u, e0, e1, e2, e6, er]
  | 2, _ =>
    have ⟨e0, e1, e2, e6, er⟩ := replay_err2 m (hok 0 (by omega)) (hok 1 (by omega)) hz
    match k, hk with
    | 0, _ | 1, _ | 2, _ => simp [u, e0, e1, e2, e6, er]

/-! ## Mutant: the exit commits no more than the prefix before it

`replay_ow_exit` fails with `upTo slot (j + 1)`: at `j = 0` the exiting slot's own copy is not
committed. Witness: `ok_0 = 0`, `val_0 = 1`, `s_0 = 0`. -/
theorem replay_ow_exit_not_next : ∃ m : Mem, m (1, [0]) = 0 ∧
    exec prog.body 100 body1 m (3, []) ≠ Psync.runAll (Psync.upTo slot 1) m (3, []) := by
  let m : Mem := fun l => if l = (2, [0]) then 1 else 0
  have h0 : m (1, [0]) = 0 := by simp [m]
  refine ⟨m, h0, ?_⟩
  rw [(replay_err0 m h0).1]
  simp [m, Psync.runAll, Psync.upTo, slotTo]

/-- Generated replay agrees with sequential guarded exits on its three output slots. -/
theorem replay_ow_seqX (m : Mem) (j : Nat) (hj : j < 3)
    (hok : ∀ i, i < j → m (1, [i]) ≠ 0) (hz : m (1, [j]) = 0)
    (k : Nat) (hk : k < 3) :
    exec prog.body 100 body1 m (3 + k, []) =
      (Psync.seqX [guardedSlot 0, guardedSlot 1, guardedSlot 2] m).1 (3 + k, []) ∧
    (Psync.seqX [guardedSlot 0, guardedSlot 1, guardedSlot 2] m).2 =
      some (exec prog.body 100 body1 m (6, [])) ∧
    exec prog.body 100 body1 m (0, []) = 1 := by
  rw [guardedReplay_prefix m j hj hok hz]
  obtain ⟨hs, he, hr⟩ := replay_ow_exit m j hj hok hz k hk
  exact ⟨hs, congrArg some he.symm, hr⟩

/-! ## Mutant: every slot aimed at `s_0` is not independent -/
theorem allOnS0_dependent : ¬ Psync.Independent (slotTo (fun _ => 3) 0) (slotTo (fun _ => 3) 1) :=
  fun h => (h.1 (3, []) rfl).2 rfl

end PsyncCharon.Replay_ow

#print axioms PsyncCharon.Replay_ow.replay_ow_runAll
#print axioms PsyncCharon.Replay_ow.allOnS0_dependent
#print axioms PsyncCharon.Replay_ow.replay_ow_exit
#print axioms PsyncCharon.Replay_ow.replay_ow_exit_not_next

#print axioms PsyncCharon.Replay_ow.guardedSlot_zero
#print axioms PsyncCharon.Replay_ow.guardedSlot_nonzero
#print axioms PsyncCharon.Replay_ow.guardedReplay_prefix
#print axioms PsyncCharon.Replay_ow.guardedUpTo_prefix
#print axioms PsyncCharon.Replay_ow.unguarded_not_prefix
#print axioms PsyncCharon.Replay_ow.replay_ow_seqX
