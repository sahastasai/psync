# family: the One that every project imports

`Family.lean` is the shared base of the eight lanes (`/mnt/ssrhdd/handoff/EIGHT-LANES.md`). Each project states its result as a lane instance, and the run theorem is proved once, here.

| Declaration | What it says |
|---|---|
| `Family.run`, `Family.Agree` | a run of n steps; two steps agree from every world |
| `Family.yoga` | per-step agreements give agreement of the whole run |
| `Family.Lane`, `Family.family` | steps agree at every world, so runs agree from every world |
| `Family.yoga_inv`, `Family.LaneInv`, `Family.family_inv` | steps agree on reachable states only (an invariant `Inv` that `Init` starts and the spec's step keeps), so runs agree from every `Init` world |
| `Family.Lane.toLaneInv`, `Family.family_of_inv` | a `Lane` is the `LaneInv` with `Inv = True` |

Core Lean only: no dependencies. `#print axioms` of `family` and `family_inv` is empty. Built and tested on Lean v4.22.0.

## Using it
A project vendors this repository at a pinned commit and requires it by path:

```toml
[[require]]
name = "family"
path = "vendor/family"
```

## Checking a project's lanes
Add one file that imports the project's modules:

```lean
import Family.Check
import MyProject
#family_check [MyProject.myLane]
```

`#family_check` lists every constant of type `Family.Lane` or `Family.LaneInv` (or a function returning one), with its axioms. It is an **error**, which fails `lake build`, if:
- any of them uses `sorryAx`;
- any of them uses an axiom outside `propext`, `Quot.sound` and `Classical.choice`. That includes `Lean.ofReduceBool`, from `native_decide` and `bv_decide`;
- a named lane is missing.

## Tests
`bash tests/run.sh`:
- `Clean` must pass;
- `Sorry`, `Native` (`native_decide`) and `Missing` must each fail through the checker, not through an unrelated error.

## Drift
`tools/pin-check.sh REPO PREFIX` passes only if the vendored copy is exactly a canonical commit (tree hashes), and says whether it lags `main`. A local edit fails with DRIFT.

## Timing
`Family.Timing` (Forge, from `ideas/lean/TimingLane.lean`): `TimingFacts` (`step_ok`, `sampled_ok` per netlist, `structural` per configuration), `closes`, `lane` and `fmax_family`: at every period at or above the bound, the routed run equals the specification run. No axioms. `tests/Timing.lean` is the counter family, checked as a lane.

## Abstraction
`Family.Abs` (Gargi, from `ideas/lean/FamilyAbs.lean`): `FamilyAbs.LaneA` gives the model its own world and an `abs` map to the spec, and `family_abs` proves agreement up to `abs` (no axioms). `LaneA.ofLaneInv` and `family_inv_of_abs` make `LaneInv` the case `abs = id`. Use it with `open Family`.

## Conditional lanes
A lane given by a function with hypothesis arguments (such as `gen_ok` passed in) is listed as `CONDITIONAL on [...]`. That is not an error, but it is not a proof that any object satisfies them.

## What the object is
Each lane docstring carries one line `object: <what impl is> (<how gen_ok is established>)`; `#family_check` prints it, or `object: UNSTATED`. It is a label, not a check: it stops `impl := model` from being read as the hardware.

## The trusted base (D135, owner ruling 2026-11-30)
`Family.ChipText model impl c` (Vera) is the one chip premise: a lane takes it and stays on standard axioms. Per-chip discharges live in modules under a `ChipText/` directory (or modules named after `tcb [...]`, for the one ROM fact). `#family_check` collects each lane's axioms up to its discharges, so the lane must be standard. Each discharge may add only `Lean.ofReduceBool`, reported once as `TCB: ofReduceBool (D135): <modules>`. `ofReduceBool` anywhere else, or `sorryAx` in a discharge, is BAD. Fixtures: Tcb (pass), TcbSorry (fail).

## Machine-readable summary
`tools/check.sh --json FILE DIR…` also writes `FILE` (schema `family-check/1`, via `tools/summary.py`). It holds only what the run observed:
- `started`, `finished` and `seconds`;
- `green`;
- `tcb.ofReduceBool_D135` (the module list);
- per project: `dir`, `head` (git commit), `lake_rc`, `green`, `tcb` (its line), `missing`, `bad_discharges`, `errors`;
- per lane: `name`, `module`, `axioms`, `discharges`, `conditional_on`, `bad`, `object` (null if unstated) and `object_source` (docstring / module doc / unstated).

No plans or estimates. It needs python3.
