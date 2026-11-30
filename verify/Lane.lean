import Certs
import Family

/-!
# psync as a member of the family

`Family` (the shared base, vendored at `vendor/family`) proves once that a
run of the object equals a run of the specification, for any lane that brings two step facts:
`step_ok` (each step of the model agrees with the spec) and `gen_ok` (the object's step agrees
with the model). This file states psync as such a lane:

- a **step** is one rewritten region, run in some world;
- the **spec** of a region is its statements run in program order;
- the **model** is the schedule psync generated: its levels of chains, run in the interleaving the
  executor chose (`exec`);
- the **object** is the compiled region.

`step_ok` is `check_sound` (proved), through the adapter `Region.agree`. `gen_ok` is P5: that the
compiled region runs its plan. It is a field of the configuration (`Program.p5`), so it is
stated wherever the theorem is used. `cargo psync check` validates the plan's structure against
MIR, and `scripts/plan-run.sh` tests plan = run. Neither is proved here.

**Premises on states.** `check_sound` needs the certificate's independence to be real (`hind`).
Some of it holds only in some worlds: `files = "distinct"` holds where different names are
different files (no links), and hidden certificates hold on the state outside their observed
places. So the system here (`SysInv`) needs its steps to commute only on states satisfying `Inv`,
an invariant every step keeps. The lane is therefore a `LaneInv`: its runs start in `Inv` (`Init`)
and stay there (`keep`). A premise of this kind is thus stated as `Inv`, never assumed. A system
whose steps commute everywhere is the case `Inv = fun _ => True` (`SysInv.ofSys`).
-/

namespace PsyncLane
open Family PsyncWorld PsyncCert

variable {S A : Type}

/-- Steps `A` on states `S` whose independence holds on the states satisfying `Inv`, which every
step keeps. -/
structure SysInv (S A : Type) where
  run : A → S → S
  Inv : S → Prop
  pres : ∀ a s, Inv s → Inv (run a s)
  Ind : A → A → Prop
  comm : ∀ a b, Ind a b → ∀ s, Inv s → run b (run a s) = run a (run b s)

/-- A system whose steps commute in every state. -/
def SysInv.ofSys (T : Sys S A) : SysInv S A where
  run := T.run
  Inv := fun _ => True
  pres := fun _ _ _ => trivial
  Ind := T.Ind
  comm := fun a b h s _ => T.comm a b h s

/-- Steps in order, on any state. -/
def SysInv.runAll (T : SysInv S A) : List A → S → S
  | [], s => s
  | a :: as, s => T.runAll as (T.run a s)

theorem SysInv.runAll_pres (T : SysInv S A) : ∀ (as : List A) (s : S), T.Inv s → T.Inv (T.runAll as s)
  | [], _, h => h
  | a :: as, s, h => T.runAll_pres as (T.run a s) (T.pres a s h)

/-- The system on the states satisfying `Inv`, where independence holds in every state. -/
def SysInv.sub (T : SysInv S A) : Sys {s // T.Inv s} A where
  run a s := ⟨T.run a s.1, T.pres a s.1 s.2⟩
  Ind := T.Ind
  comm a b h s := Subtype.ext (T.comm a b h s.1 s.2)

theorem SysInv.sub_runAll (T : SysInv S A) :
    ∀ (as : List A) (s : {s // T.Inv s}), (T.sub.runAll as s).1 = T.runAll as s.1
  | [], _ => rfl
  | a :: as, s => T.sub_runAll as (T.sub.run a s)

/-- One rewritten region: a certificate the checker accepts, and a meaning of its statements
under which the certificate's independence is real (`hind`, the footprint premise). -/
structure Region (T : SysInv S A) where
  cert : Cert
  op : Nat → A
  hind : ∀ i j, cert.ind i j = true → T.Ind (op i) (op j)
  hc : check cert = true

/-- The region as written: its statements in program order. -/
def Region.spec {T : SysInv S A} (r : Region T) (s : S) : S :=
  T.runAll ((List.range r.cert.nodes.length).map r.op) s

/-- The executions the region's schedule allows: each level's chains interleaved. -/
def Region.Allowed {T : SysInv S A} (r : Region T) (ms : List (List A)) : Prop :=
  Execs (r.cert.levels.map (List.map (List.map r.op))) ms

/-- **The adapter** (`check_sound` in the family's form): for any choice of allowed execution, a
function of the world, the region as scheduled agrees with the region as written on every
state satisfying `Inv`. Over a `Sys` (`Inv = True`) this is `Agree` itself
(`Region.agree_sys`). -/
theorem Region.agree {T : SysInv S A} (r : Region T) (exec : S → List (List A))
    (hx : ∀ s, r.Allowed (exec s)) (s : S) (hs : T.Inv s) :
    T.runAll (exec s).flatten s = r.spec s := by
  have h := check_sound T.sub r.cert r.op r.hind r.hc (hx s) ⟨s, hs⟩
  have h' := congrArg Subtype.val h
  rwa [T.sub_runAll, T.sub_runAll] at h'

/-- `Region.agree` with `Inv = True`: the plain `Agree` that `Lane.step_ok` asks for. -/
theorem Region.agree_sys {T : Sys S A} (r : Region (SysInv.ofSys T)) (exec : S → List (List A))
    (hx : ∀ s, r.Allowed (exec s)) :
    Agree r.spec (fun s => (SysInv.ofSys T).runAll (exec s).flatten s) :=
  fun s => r.agree exec hx s trivial

/-- A configuration of psync: a program of rewritten regions over one world, the executor's
choice at each run, and the compiled code with P5's premise. -/
structure Program (T : SysInv S A) where
  region : Nat → Region T
  /-- The interleaving the executor chose for the `i`-th region run, in world `s`. -/
  exec : Nat → S → List (List A)
  allowed : ∀ i s, (region i).Allowed (exec i s)
  /-- The compiled code of the `i`-th region run. -/
  impl : Nat → S → S
  /-- P5, plan = run: the compiled region runs its schedule. Validated by `cargo psync check`
  and tested by `scripts/plan-run.sh`; not proved. -/
  p5 : ∀ i s, T.Inv s → impl i s = T.runAll (exec i s).flatten s

/-- **psync, a member of the family.** `step_ok` is `check_sound` (`Region.agree`), `gen_ok` is
P5 (`Program.p5`). Runs start in `Inv` and stay there.

object: the compiled region, `Program.impl` (gen_ok: the premise `Program.p5`, plan = run; `cargo psync check` validates the plan against MIR, `scripts/plan-run.sh` tests it; not proved) -/
def lane (T : SysInv S A) : LaneInv where
  Config := Program T
  World := fun _ => S
  spec := fun p i => (p.region i).spec
  model := fun p i s => T.runAll (p.exec i s).flatten s
  impl := fun p i => p.impl i
  Init := fun _ s => T.Inv s
  Inv := fun _ _ s => T.Inv s
  init_inv := fun _ _ h => h
  keep := fun _ _ v h => T.runAll_pres _ v h
  step_ok := fun p i v h => (p.region i).agree (p.exec i) (p.allowed i) v h
  gen_ok := fun p i v h => p.p5 i v h

/-- **The theorem for psync.** For any program of certified regions, any choice of interleavings,
and any compiled code that runs its plans (P5), `n` region runs of the compiled code end where the
program as written ends, from every world satisfying `Inv`. -/
theorem psync_family (T : SysInv S A) (p : Program T) (n : Nat) (w : S) (h : T.Inv w) :
    run p.impl n w = run (fun i => (p.region i).spec) n w :=
  family_inv (lane T) p n w h

/-! ## A generated certificate as a region

Any certificate in `Certs.lean` that the checker accepts is a region, in any system whose
independence covers the certificate's (the footprint premise `hind`). For example `c49`
(`peek_both`, the driver fixture): -/

example (T : SysInv S A) (op : Nat → A)
    (hind : ∀ i j, PsyncCerts.c49.ind i j = true → T.Ind (op i) (op j)) : Region T :=
  ⟨PsyncCerts.c49, op, hind, PsyncCerts.c49_ok⟩

end PsyncLane

#print axioms PsyncLane.psync_family
