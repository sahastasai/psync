import CharonReplayOwEq
import LoopReplay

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

/-! ## Mutant: every slot aimed at `s_0` is not independent -/
theorem allOnS0_dependent : ¬ Psync.Independent (slotTo (fun _ => 3) 0) (slotTo (fun _ => 3) 1) :=
  fun h => (h.1 (3, []) rfl).2 rfl

end PsyncCharon.Replay_ow

#print axioms PsyncCharon.Replay_ow.replay_ow_runAll
#print axioms PsyncCharon.Replay_ow.allOnS0_dependent
#print axioms PsyncCharon.Replay_ow.replay_ow_exit
#print axioms PsyncCharon.Replay_ow.replay_ow_exit_not_next
