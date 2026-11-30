import Lean
import Family
import Family.Abs

/-!
# `#family_check`: every lane instance, standard axioms only

Run in one file of a project that imports all of the project's modules:

```lean
import Family.Check
import MyProject
#family_check                      -- list every lane, fail on a bad axiom
#family_check [MyProject.myLane]   -- also fail if a named lane is missing
```

A *lane instance* is any constant whose type is `Family.Lane`, `Family.LaneInv` or
`Family.FamilyAbs.LaneA`, or a function returning one
(`∀ …, Family.LaneInv`). For each, the command collects the axioms its definition depends on,
and **errors** if one is `sorryAx` or anything outside `propext`, `Quot.sound` and
`Classical.choice`. `Lean.ofReduceBool` (used by `native_decide` and `bv_decide`) is not
standard, so it fails too. The error makes `lake build` of that file fail.

A lane given by a function with hypothesis arguments (for example `gen_ok` passed in) is
listed as `CONDITIONAL on [...]`: not an error, but not a proof that the object satisfies them.

**What the object is.** Axioms and hypotheses do not say whether a lane's `impl` is the real
object or the model again. So each lane's docstring carries one line

```
object: <what impl is> (<how gen_ok is established>)
```

for example `object: the emitted RTL text at κ (gen_ok: bv_decide per text)` or
`object: the model itself (impl := model; the emitted Rust is not linked)`. The check prints it,
and prints `object: UNSTATED` for a lane without one. A lane's own docstring wins; otherwise
the declaring module's `/-! -/` docstring is searched (shown as "from module doc"). (A label, not checked: the line is the
lane author's claim, shown so that no reader takes `impl := model` for the hardware.)
-/

namespace Family.Check
open Lean Elab Command

/-- The axioms the owner calls standard. -/
def standardAxioms : List Name := [``propext, ``Quot.sound, ``Classical.choice]

/-- Whether `e` is `Family.Lane`, possibly under binders. -/
def returnsLane : Expr → Bool
  | .forallE _ _ b _ => returnsLane b
  | .mdata _ b => returnsLane b
  | .const n _ => n == ``Family.Lane || n == ``Family.LaneInv || n == ``Family.FamilyAbs.LaneA
  | _ => false

/-- Every lane instance in the environment, sorted by name. The package's own
declarations (constructors, `Lane.toLaneInv`) are not instances. -/
def laneInstances (env : Environment) : Array Name :=
  let found := env.constants.fold (init := #[]) fun acc n ci =>
    if returnsLane ci.type && !n.isInternal && !(`Family).isPrefixOf n then acc.push n else acc
  found.qsort (·.toString < ·.toString)

/-- The hypotheses (arguments whose type is a proposition) a lane instance takes. A lane with
hypotheses is *conditional*: it holds for every argument that satisfies them, which is not a
proof that any object does. -/
def hypotheses (n : Name) : CommandElabM (Array String) := liftTermElabM do
  let ci ← getConstInfo n
  Meta.forallTelescopeReducing ci.type fun xs _ => do
    let mut hs := #[]
    for x in xs do
      if ← Meta.isProp (← Meta.inferType x) then
        hs := hs.push s!"{(← x.fvarId!.getDecl).userName}"
    return hs

/-- The `object:` line of `n`'s docstring, or `UNSTATED`. -/
def objectLine (env : Environment) (n : Name) : CommandElabM String := do
  let find (doc : String) : Option String :=
    ((doc.splitOn "\n").find? (fun l => l.trimLeft.startsWith "object:")).map
      fun l => (l.trimLeft.drop "object:".length).trim
  if let some doc ← findDocString? env n then
    if let some o := find doc then return o
  -- Fall back to the module docstrings (`/-! ... -/`) of the module that declares `n`.
  if let some idx := env.getModuleIdxFor? n then
    let mod := env.header.moduleNames[idx.toNat]!
    for d in getModuleDoc? env mod |>.getD #[] do
      if let some o := find d.doc then return s!"{o}  (from module doc)"
  else
    -- `n` is declared in the file being checked.
    for d in (getMainModuleDoc env).toArray do
      if let some o := find d.doc then return s!"{o}  (from module doc)"
  return "UNSTATED"

/-- The axioms outside `standardAxioms` that `n` depends on. -/
def badAxioms (n : Name) : CommandElabM (Array Name) := do
  let axs ← collectAxioms n
  return axs.filter (!standardAxioms.contains ·)

/-- `#family_check` and `#family_check [a, b]`: see the module docstring. -/
syntax (name := familyCheck) "#family_check" ("[" ident,* "]")? : command

@[command_elab familyCheck] def elabFamilyCheck : CommandElab := fun stx => do
  let env ← getEnv
  let lanes := laneInstances env
  let mut lines := #[s!"family check: {lanes.size} lane instance(s)"]
  let mut failed := false
  for n in #[``Family.family, ``Family.family_inv, ``Family.FamilyAbs.family_abs] ++ lanes do
    let bad ← badAxioms n
    let axs ← collectAxioms n
    let mod := (env.getModuleIdxFor? n).map (fun i => env.header.moduleNames[i.toNat]!) |>.getD `this
    let hs ← if lanes.contains n then hypotheses n else pure #[]
    let cond := if hs.isEmpty then "" else s!"  CONDITIONAL on {hs.toList}"
    lines := lines.push s!"  {n} ({mod}): axioms {axs.toList}{cond}{if bad.isEmpty then "" else s!"  BAD: {bad.toList}"}"
    if lanes.contains n then
      lines := lines.push s!"      object: {← objectLine env n}"
    if !bad.isEmpty then failed := true
  let opt := stx[1]
  let expected : Array Name :=
    if opt.getNumArgs == 3 then opt[1].getSepArgs.map (·.getId)
    else if opt.getNumArgs == 1 then opt[0][1].getSepArgs.map (·.getId) else #[]
  for e in expected do
    unless lanes.contains e do
      lines := lines.push s!"  MISSING expected lane: {e}"
      failed := true
  let msg := "\n".intercalate lines.toList
  if failed then logError msg else logInfo msg

end Family.Check
