import Cert

/-!
# Loop certificates (P3)

What `psync-cert` writes for a prefetched loop, and the decidable checker. Split from
`LoopRegion.lean` so that the generated `Certs.lean` can import it (`LoopRegion.lean` imports
`Lane`, which imports `Certs`). The meaning of a certificate, `LoopRegion.agree`, is in
`LoopRegion.lean`.

In a place, the segment `item` stands for *the current item's own object*. `checkLoop` decides,
across two different items, that the blocks that move past each other are independent, and in
doing so treats two `item` segments as different objects: the premise **P3a, distinct items**.
-/

namespace PsyncLoop
open PsyncCert

/-! ## The certificate -/

/-- Overlap of two places of *different* items: `item` against `item` at the same position never
meets (P3a); `item` against anything else may, as a hole does. -/
def overlapAcross (holes : List Nat) (item : Nat) : Place → Place → Bool
  | [], _ => true
  | _, [] => true
  | a :: as, b :: bs =>
    if a == item && b == item then false
    else if a == b then overlapAcross holes item as bs
    else holes.contains a || holes.contains b || a == item || b == item

def anyOverlapAcross (holes : List Nat) (item : Nat) (xs ys : List Place) : Bool :=
  xs.any fun p => ys.any fun q => overlapAcross holes item p q

/-- Block `a` of one item and block `b` of a different item are independent. -/
def indAcross (holes : List Nat) (item : Nat) (a b : Node) : Bool :=
  !anyOverlapAcross holes item a.writes (b.reads ++ b.writes) &&
    !anyOverlapAcross holes item b.writes a.reads

/-- A prefetched loop's certificate. A loop without fission has an empty `carried` node. -/
structure LoopCert where
  /-- An item's prefix (`prefix` is a Lean keyword). -/
  pre : Node
  rest : Node
  carried : Node := {reads := [], writes := []}
  /-- The segment that stands for the current item's own object. -/
  item : Nat
  holes : List Nat := []
  /-- The prefix may exit (`?`, `return`, `break`, a panic). -/
  exits : Bool := false
  /-- `#[psync::speculate]`: running later items' prefixes past an exit is harmless. -/
  speculate : Bool := false
  /-- The prefix's own places: its outputs and its exit slot. They die with the loop. -/
  own : List Place := []
  /-- The carried part may exit (`take_then_write`: `return Err(..)` after `pending.remove`).
  The generated code runs every item's carried part first and replays that exit at its item's
  turn, so later items' carried parts have run past it. -/
  carriedExits : Bool := false
  /-- Places that die when the function exits early: owned locals such as `pending`. Later
  carried parts may write only these (and their own places) past an exit. -/
  dead : List Place := []
  /-- `#[psync::independent]`: the user says the items do not interfere (P9). It waives `pp` and
  `rp`, and the certificate then relies on the hint. -/
  independent : Bool := false
  deriving Repr

def LoopCert.pp (c : LoopCert) : Bool := c.independent || indAcross c.holes c.item c.pre c.pre
def LoopCert.rp (c : LoopCert) : Bool := c.independent || indAcross c.holes c.item c.rest c.pre
def LoopCert.pc (c : LoopCert) : Bool := indAcross c.holes c.item c.pre c.carried
def LoopCert.rc (c : LoopCert) : Bool := indAcross c.holes c.item c.rest c.carried

/-- `prefetch_exits`' `dead`: if the prefix may exit, it writes only its own places, unless the
loop is `speculate`. -/
def LoopCert.deadOK (c : LoopCert) : Bool :=
  (!c.exits || c.speculate || c.pre.writes.all fun w => c.own.any fun o => o.isPrefixOf w) &&
    (!c.carriedExits || c.speculate ||
      c.carried.writes.all fun w => (c.own ++ c.dead).any fun o => o.isPrefixOf w)

/-- The decidable checker for a loop certificate. -/
def checkLoop (c : LoopCert) : Bool := c.pp && c.rp && c.pc && c.rc && c.deadOK

/-- Rests of two different items are independent: needed when the ready rests of a streamed loop
run together on threads (`ParRests.lean`). -/
def LoopCert.rr (c : LoopCert) : Bool := indAcross c.holes c.item c.rest c.rest

/-- The checker for a loop whose ready rests run on threads. -/
def checkParRests (c : LoopCert) : Bool := checkLoop c && c.rr


/-- The certificate without the places under any of `obs`: state measured on purpose, as
`Cert.hiding` does for a region. `psync-cert` lists those places in the blocks like any other
and proves `checkLoop (c.hiding obs)`, and, when they matter, `checkLoop c = false`: the loop
is equivalent on everything but the observed state. -/
def LoopCert.hiding (c : LoopCert) (obs : List Place) : LoopCert :=
  let keep := fun p : Place => !obs.any fun o => o.isPrefixOf p
  let hide := fun n : Node => { reads := n.reads.filter keep, writes := n.writes.filter keep }
  { c with pre := hide c.pre, rest := hide c.rest, carried := hide c.carried }

theorem LoopCert.hiding_nil (c : LoopCert) : c.hiding [] = c := by
  obtain ⟨⟨pr, pw⟩, ⟨rr, rw⟩, ⟨cr, cw⟩, _, _, _, _, _, _, _, _⟩ := c
  simp [LoopCert.hiding, List.filter_eq_self]

/-- An observed counter (`h/ACTIVE`, segment `[7, 8]`) that every item's prefix writes: the loop
is checked only with it hidden. -/
def countedFanOut : LoopCert where
  pre := { reads := [[0, 1, 9], [7, 8]], writes := [[0, 2, 9], [4, 9], [7, 8]] }
  rest := { reads := [[0, 2, 9], [4, 9], [0, 3]], writes := [[0, 3]] }
  item := 9
  exits := true
  own := [[0, 2, 9], [4, 9]]

theorem countedFanOut_hidden_ok : checkLoop (countedFanOut.hiding [[7, 8]]) = true := by decide
theorem countedFanOut_strict : checkLoop countedFanOut = false := by decide

end PsyncLoop
