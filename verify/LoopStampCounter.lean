import LoopStampBump
import LoopCounter

/-! Foreign writes from LoopCounter's write sites. The write before item `a` is one step `i` of a
counter-guarded loop `(n, f, g, d)`: it reads `f i s`, writes `g i`, and bumps iff `d` reports
it dirty. LoopCounter's `Clean g d` gives `CleanW`, so the stamped window is the loop under those
writes; under `CInv` the slot's (epoch, state) is exactly that loop's `cstep`. -/
namespace PsyncLoop
open Psync
variable {Loc Val B : Type}

/-- Schedule `site`: before item `a`, run step `i` of the counter-guarded loop `(n, f, g, d)`. -/
def counterEnv (n : Nat) (f : Nat → (Loc → Val) → B) (g : Nat → B → (Loc → Val) → (Loc → Val))
    (d : Nat → B → (Loc → Val) → Bool) (site : Nat → Option Nat) : Env Loc Val :=
  fun a => (site a).map fun i => (fun s => decide (i < n) && d i (f i s) s, sstep n f g i)

/-- LoopCounter's `Clean` at every write site gives `CleanW` for any schedule of those sites. -/
theorem Clean.cleanW {n : Nat} {f : Nat → (Loc → Val) → B}
    {g : Nat → B → (Loc → Val) → (Loc → Val)} {d : Nat → B → (Loc → Val) → Bool}
    (hc : Clean g d) (site : Nat → Option Nat) : CleanW (counterEnv n f g d site) := by
  intro a d' f' h s hd
  cases hs : site a with
  | none => simp [counterEnv, hs] at h
  | some i =>
    simp only [counterEnv, hs, Option.map, Option.some.injEq, Prod.mk.injEq] at h
    obtain ⟨rfl, rfl⟩ := h
    unfold sstep
    split
    · exact hc i _ s (by simpa [*] using hd)
    · rfl

/-- Under `CInv`, a slot's (epoch, state) is the counter-guarded loop's `cstep` at its site. -/
theorem interfere_counterEnv (n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (d : Nat → B → (Loc → Val) → Bool)
    (site : Nat → Option Nat) (a i v : Nat) (s : Loc → Val) (buf : Nat → B × Nat)
    (hs : site a = some i) (h : CInv f (s, v, buf)) :
    interfere (counterEnv n f g d site) a v s =
      ((cstep n f g d i (s, v, buf)).2.1, (cstep n f g d i (s, v, buf)).1) := by
  have hb : (if (buf i).2 = v then (buf i).1 else f i s) = f i s := by
    split
    · exact (h i).2 ‹_›
    · rfl
  by_cases hi : i < n <;> simp [interfere, counterEnv, hs, cstep, sstep, hi, hb]

/-- **Stamped window = the loop under foreign LoopCounter writes**, given LoopCounter's `Clean`. -/
theorem stampSlide_counter_eq (c : OpCfg Loc Val) (w n : Nat) (f : Nat → (Loc → Val) → B)
    (g : Nat → B → (Loc → Val) → (Loc → Val)) (d : Nat → B → (Loc → Val) → Bool)
    (hc : Clean g d) (site : Nat → Option Nat) (m a : Nat) (s : State Loc Val)
    (v stamp : Nat) (ls : List (Buf Loc Val)) (h : SInv c w a m s v stamp ls) :
    stampSlideEnv c w (counterEnv n f g d site) a m v stamp ls s =
      recoverEnv c (counterEnv n f g d site) a m s :=
  stampSlideEnv_eq_recoverEnv c w _ (hc.cleanW site) m a s v stamp ls h

/-- Mutant: LoopVersion's site (`s true := s true + 1`) scheduled before item 0, never bumping.
It is not `Clean`, and its slot is not `CleanW`: from `0` it writes without a bump. -/
theorem counterEnv_no_bump_breaks :
    ¬ Clean vg (fun _ _ _ => false) ∧
    ¬ CleanW (counterEnv 2 vf vg (fun _ _ _ => false) fun a => if a = 0 then some 0 else none) :=
  ⟨fun h => absurd (congrFun (h 0 0 (fun _ => 0) rfl) true) (by simp [vg]),
   fun h => absurd (congrFun (h 0 _ _ rfl (fun _ => 0) rfl) true) (by simp [sstep, vf, vg])⟩
end PsyncLoop

/-- info: 'PsyncLoop.Clean.cleanW' depends on axioms: [propext] -/
#guard_msgs in
#print axioms PsyncLoop.Clean.cleanW
/-- info: 'PsyncLoop.interfere_counterEnv' depends on axioms: [propext, Quot.sound] -/
#guard_msgs in
#print axioms PsyncLoop.interfere_counterEnv
/-- info: 'PsyncLoop.stampSlide_counter_eq' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in
#print axioms PsyncLoop.stampSlide_counter_eq
/-- info: 'PsyncLoop.counterEnv_no_bump_breaks' depends on axioms: [propext] -/
#guard_msgs in
#print axioms PsyncLoop.counterEnv_no_bump_breaks
