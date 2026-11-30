/-
  The family: one theorem, every configuration, every lane (Gītā 7.29–30).
  *sādhibhūtādhidaivaṃ māṃ sādhiyajñaṃ ca ye viduḥ*: know the One *together with*
  (saha → sa-, A. 6.3.82) the objects, the powers that govern them, and the work.
  - adhibhūta: an object (an RTL text, a compiled Rust program, a routed netlist);
  - adhidaiva: what produces the object from a configuration (generator, macro, Vivado);
  - adhiyajña: the step, where the work is done (a route or unit step, a region, a round).
  A lane proves only its step lemma, for its generator at every configuration.
  The whole is proved once, here.

  Packaged from `ideas/lean/Family.lean` (the LaneInv version, 2026-11-29). The declarations
  are unchanged, inside `namespace Family` so that `run` and `Agree` do not collide with the
  importing projects' names. `Lane.toLaneInv` (below) is the package's one addition.
-/
namespace Family

def run {W : Type} (step : Nat → W → W) : Nat → W → W
  | 0, w => w
  | n + 1, w => step n (run step n w)

def Agree {W : Type} (p q : W → W) : Prop := ∀ w, q w = p w

theorem yoga {W : Type} (orig plan ran : Nat → W → W) :
    ∀ n, (∀ i, i < n → Agree (orig i) (plan i)) → (∀ i, i < n → Agree (plan i) (ran i)) →
      ∀ w, run ran n w = run orig n w
  | 0, _, _, _ => rfl
  | n + 1, cert, p5, w => by
      show ran n (run ran n w) = orig n (run orig n w)
      rw [yoga orig plan ran n (fun i hi => cert i (Nat.lt_succ_of_lt hi))
            (fun i hi => p5 i (Nat.lt_succ_of_lt hi)) w,
          p5 n (Nat.lt_succ_self n), cert n (Nat.lt_succ_self n)]

/-- A member of the family. `Config` is the configuration space (EdForge's generics,
psync's accepted programs, uBFT's (n, f)). The three step families are the specification,
the model of the generator's output, and what the object executes. -/
structure Lane where
  Config : Type
  World : Config → Type
  spec : (c : Config) → Nat → World c → World c
  model : (c : Config) → Nat → World c → World c
  impl : (c : Config) → Nat → World c → World c
  /-- adhiyajña: each step of the model agrees with the spec, at every configuration. -/
  step_ok : ∀ c i, Agree (spec c i) (model c i)
  /-- adhidaiva: the generator's object agrees with the model, step by step, at every
  configuration (for psync, P5's validation; for EdForge, the generator = model check). -/
  gen_ok : ∀ c i, Agree (model c i) (impl c i)

/-- The family theorem: for every lane and every configuration, the object's whole run
equals the specification's, from every world. Each lane brings only its two step facts. -/
theorem family (L : Lane) (c : L.Config) (n : Nat) (w : L.World c) :
    run (L.impl c) n w = run (L.spec c) n w :=
  yoga (L.spec c) (L.model c) (L.impl c) n (fun i _ => L.step_ok c i) (fun i _ => L.gen_ok c i) w

/-- The general form (Panini's question, 2026-11-29): steps need agree only on the states
the spec reaches, i.e. under an invariant `Inv i` that holds at the start and that the
spec's step keeps. Loops (P3) and hardware (reachable states only) need this form.
`yoga` is the special case `Inv = fun _ _ => True`. -/
theorem yoga_inv {W : Type} (spec model impl : Nat → W → W) (Inv : Nat → W → Prop) (w : W)
    (h0 : Inv 0 w)
    (keep : ∀ i v, Inv i v → Inv (i + 1) (spec i v))
    (step_ok : ∀ i v, Inv i v → model i v = spec i v)
    (gen_ok : ∀ i v, Inv i v → impl i v = model i v) :
    ∀ n, run impl n w = run spec n w ∧ Inv n (run spec n w)
  | 0 => ⟨rfl, h0⟩
  | n + 1 => by
      obtain ⟨ih, hi⟩ := yoga_inv spec model impl Inv w h0 keep step_ok gen_ok n
      refine ⟨?_, keep n _ hi⟩
      show impl n (run impl n w) = spec n (run spec n w)
      rw [ih, gen_ok n _ hi, step_ok n _ hi]

/-- A lane whose steps agree on reachable states: `Init` says where runs start. -/
structure LaneInv where
  Config : Type
  World : Config → Type
  spec : (c : Config) → Nat → World c → World c
  model : (c : Config) → Nat → World c → World c
  impl : (c : Config) → Nat → World c → World c
  Init : (c : Config) → World c → Prop
  Inv : (c : Config) → Nat → World c → Prop
  init_inv : ∀ c w, Init c w → Inv c 0 w
  keep : ∀ c i v, Inv c i v → Inv c (i + 1) (spec c i v)
  step_ok : ∀ c i v, Inv c i v → model c i v = spec c i v
  gen_ok : ∀ c i v, Inv c i v → impl c i v = model c i v

theorem family_inv (L : LaneInv) (c : L.Config) (n : Nat) (w : L.World c) (h : L.Init c w) :
    run (L.impl c) n w = run (L.spec c) n w :=
  (yoga_inv (L.spec c) (L.model c) (L.impl c) (L.Inv c) w (L.init_inv c w h) (L.keep c)
    (L.step_ok c) (L.gen_ok c) n).1

/-- A `Lane` is the `LaneInv` with `Init` and `Inv` everywhere true, so `family` is the
special case of `family_inv`. -/
def Lane.toLaneInv (L : Lane) : LaneInv where
  Config := L.Config
  World := L.World
  spec := L.spec
  model := L.model
  impl := L.impl
  Init := fun _ _ => True
  Inv := fun _ _ _ => True
  init_inv := fun _ _ _ => trivial
  keep := fun _ _ _ _ => trivial
  step_ok := fun c i v _ => L.step_ok c i v
  gen_ok := fun c i v _ => L.gen_ok c i v

theorem family_of_inv (L : Lane) (c : L.Config) (n : Nat) (w : L.World c) :
    run (L.impl c) n w = run (L.spec c) n w :=
  family_inv L.toLaneInv c n w trivial

end Family
