/-
  TimingLane.lean: the Fmax bound as a member of the family (GOALS §3b). Core Lean 4.
  Forge, 2026-11-30. Packaged from `ideas/lean/TimingLane.lean`, unchanged inside `namespace Family`.

  What a timing bound IS: the premise under which a placed and routed circuit *is* its
  netlist. If every path's delay fits in the clock period, each period of the silicon takes
  exactly one step of the netlist. So timing closure is `gen_ok` for the power "place and
  route" (adhidaiva), at every configuration and every period at or above the bound.

  The proof splits into three places, and only the composition is proved here:
  - `sampled_ok` (per netlist: StaSound.lean on forge/slr-spec, plus the vendor delay model):
    if every path's delay is at most `T`, the silicon samples what the netlist computes.
  - `structural` (every configuration: to be proved on the generator model): every path of
    configuration `c` has delay at most `bound c`.
  - `family` (Family.lean): step agreement gives whole-run agreement.
-/
import Family

namespace Family

/-- The timing facts of one generator family. Delays are in picoseconds. -/
structure TimingFacts where
  Config : Type
  World : Config → Type
  spec : (c : Config) → Nat → World c → World c
  model : (c : Config) → Nat → World c → World c
  /-- The step the routed silicon takes in one clock period `T`. -/
  phys : (c : Config) → (T : Nat) → Nat → World c → World c
  /-- Register-to-register paths of the routed object, and an upper bound on each one's delay
  (data arrival plus setup, minus capture skew, as `sdf_sta` computes it). -/
  Path : Config → Type
  paths : (c : Config) → List (Path c)
  delay : (c : Config) → Path c → Nat
  /-- The claimed bound: a function of the configuration's structure. -/
  bound : Config → Nat
  /-- adhiyajña, from the other lanes: the netlist step meets the specification. -/
  step_ok : ∀ c i, Agree (spec c i) (model c i)
  /-- Per netlist (StaSound + the vendor delay model, the TCB): when every path fits in `T`,
  each silicon period equals one netlist step. -/
  sampled_ok : ∀ c T, (∀ p ∈ paths c, delay c p ≤ T) → ∀ i, Agree (model c i) (phys c T i)
  /-- Every configuration: no path exceeds the structural bound. -/
  structural : ∀ c, ∀ p ∈ paths c, delay c p ≤ bound c

namespace TimingFacts

/-- Closure at every period at or above the bound: proved from `structural` and `sampled_ok`. -/
theorem closes (F : TimingFacts) (c : F.Config) (T : Nat) (h : F.bound c ≤ T) :
    ∀ i, Agree (F.model c i) (F.phys c T i) :=
  F.sampled_ok c T (fun p hp => Nat.le_trans (F.structural c p hp) h)

/-- The timing family as a `Lane`. Its configurations are pairs (configuration, period) with
the period at or above the bound; its object is the routed silicon at that period. -/
def lane (F : TimingFacts) : Lane where
  Config := { p : F.Config × Nat // F.bound p.1 ≤ p.2 }
  World := fun p => F.World p.1.1
  spec := fun p => F.spec p.1.1
  model := fun p => F.model p.1.1
  impl := fun p => F.phys p.1.1 p.1.2
  step_ok := fun p => F.step_ok p.1.1
  gen_ok := fun p => F.closes p.1.1 p.1.2 p.2

/-- **The Fmax bound, for every configuration.** At any period `T ≥ bound c`, the routed
silicon's whole run equals the specification's run, from every state. -/
theorem fmax_family (F : TimingFacts) (c : F.Config) (T : Nat) (h : F.bound c ≤ T)
    (n : Nat) (w : F.World c) :
    run (F.phys c T) n w = run (F.spec c) n w :=
  family F.lane ⟨(c, T), h⟩ n w

end TimingFacts

end Family
