import Family.Timing
import Family.Check

open Family

/-! ## A non-vacuity check: a family of counters

Configuration `k`: a `k`-bit counter whose carry chain has `k` stages of 10 ps. Its single
path has delay `10 * k`, and the bound is exactly that. The silicon model: at a period that
fits the path, it counts; below, it would sample garbage. That is modelled as
"holds its value", which is enough to show that the hypotheses are not contradictory. -/
namespace CounterFamily

def step (k : Nat) : Nat → Nat → Nat := fun _ w => (w + 1) % (2 ^ k)

def facts : TimingFacts where
  Config := Nat
  World := fun _ => Nat
  spec := step
  model := step
  phys := fun k T => if 10 * k ≤ T then step k else fun _ w => w
  Path := fun _ => Unit
  paths := fun _ => [()]
  delay := fun k _ => 10 * k
  bound := fun k => 10 * k
  step_ok := fun _ _ _ => rfl
  sampled_ok := fun k T h i w => by
    have hT : 10 * k ≤ T := h () (List.mem_singleton.mpr rfl)
    show (if 10 * k ≤ T then step k else fun _ w => w) i w = step k i w
    rw [if_pos hT]
  structural := fun _ _ _ => Nat.le_refl _

/-- A 4-bit counter at 40 ps or slower counts like its specification, for every run. -/
example (T n w : Nat) (h : 40 ≤ T) :
    run (facts.phys (4 : Nat) T) n w = run (facts.spec (4 : Nat)) n w :=
  TimingFacts.fmax_family facts (4 : Nat) T h n w

end CounterFamily

/-- The counter family as a lane: `#family_check` must list it with no axioms. -/
def counterLane : Lane := CounterFamily.facts.lane

#family_check [counterLane]
