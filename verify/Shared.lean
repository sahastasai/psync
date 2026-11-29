/-!
# Reordering is observable in a shared world (store buffering)

psync overlaps a write and a later read of a *different* key: they are independent for the
function itself. But the world is shared. Two clients, each running its program in order against
one linearizable store:

    client 1: put A; get B        client 2: put B; get A

In every interleaving of the programs as written, at least one client sees the other's write.
Let client 1 run `get B` before `put A`, which is what overlapping them allows, and both can read
the old values. No interleaving of the sequential programs produces that outcome.

So the premise "no other client observes the order of calls on different keys" is not implied
by linearizability. It is a premise about the other clients (`psync-premises.md`, P11).

    lake build PsyncVerify
-/

namespace PsyncShared

/-- A call on the shared store: write 1 to a key, or read a key. -/
inductive Call | put (k : Nat) | get (k : Nat)
  deriving DecidableEq

/-- Interleavings of `x :: xs` with `ys`, given `rest ys' = interleavings xs ys'`
(structural recursion, so `decide` can evaluate it). -/
def interleaveCons {α : Type} (x : α) (rest : List α → List (List α)) : List α → List (List α)
  | [] => (rest []).map (x :: ·)
  | y :: ys => (rest (y :: ys)).map (x :: ·) ++ (interleaveCons x rest ys).map (y :: ·)

/-- Every interleaving of two programs, each kept in order. -/
def interleavings {α : Type} : List α → List α → List (List α)
  | [], ys => [ys]
  | x :: xs, ys => interleaveCons x (interleavings xs) ys

/-- Run calls tagged with their client against a store that starts at 0 everywhere; return every
read as (client, value). -/
def reads : List (Nat × Call) → (Nat → Nat) → List (Nat × Nat)
  | [], _ => []
  | (_, .put k) :: cs, s => reads cs (fun l => if l = k then 1 else s l)
  | (c, .get k) :: cs, s => (c, s k) :: reads cs s

/-- Both clients read the old value. -/
def bothOld (rs : List (Nat × Nat)) : Bool := rs.all (·.2 == 0)

def A := 0
def B := 1
def client1 : List (Nat × Call) := [(1, .put A), (1, .get B)]
def client1Overlapped : List (Nat × Call) := [(1, .get B), (1, .put A)]
def client2 : List (Nat × Call) := [(2, .put B), (2, .get A)]

/-- $$\forall m \in \mathit{client}_1 \parallel \mathit{client}_2,\ \neg\,\mathrm{bothOld}(m)$$

Run as written, some client always sees the other's write. -/
theorem sequential_sees_a_write :
    ∀ m ∈ interleavings client1 client2, bothOld (reads m fun _ => 0) = false := by decide

/-- $$\exists m \in \mathit{client}_1' \parallel \mathit{client}_2,\ \mathrm{bothOld}(m)$$

With client 1's calls overlapped (its read finishing first), both can read the old values. -/
theorem overlapped_both_old :
    ∃ m ∈ interleavings client1Overlapped client2, bothOld (reads m fun _ => 0) = true := by decide

/-! ## The other two orders

Store buffering is a write overlapped with a later read. The other pairs are observable too, so
"keep write-then-read order" is not enough on a service other clients use. -/


/-- **Load buffering**: `get B; put A` against `get A; put B`. As written, the two reads cannot
both see the other's write. -/
def lbClient1 : List (Nat × Call) := [(1, .get B), (1, .put A)]
def lbClient1Overlapped : List (Nat × Call) := [(1, .put A), (1, .get B)]
def lbClient2 : List (Nat × Call) := [(2, .get A), (2, .put B)]

/-- Both reads saw a write. -/
def bothNew (rs : List (Nat × Nat)) : Bool := rs.all (·.2 == 1)

theorem lb_sequential : ∀ m ∈ interleavings lbClient1 lbClient2,
    bothNew (reads m fun _ => 0) = false := by decide

theorem lb_overlapped : ∃ m ∈ interleavings lbClient1Overlapped lbClient2,
    bothNew (reads m fun _ => 0) = true := by decide

/-- **Message passing**: two *reads*, `get A; get B`, against a writer `put B; put A`. As written,
a reader that sees A's new value then sees B's new value. -/
def mpReader : List (Nat × Call) := [(1, .get A), (1, .get B)]
def mpReaderOverlapped : List (Nat × Call) := [(1, .get B), (1, .get A)]
def mpWriter : List (Nat × Call) := [(2, .put B), (2, .put A)]

/-- The reader saw A new and B old: `reads` lists them in run order, so look them up by key. -/
def newAOldB (m : List (Nat × Call)) : Bool :=
  let rs := (m.zip (reads' m fun _ => 0))
  rs.any (fun p => p.1 == (1, .get A) && p.2 == 1) && rs.any (fun p => p.1 == (1, .get B) && p.2 == 0)
where
  /-- The value each call saw (0 for a put). -/
  reads' : List (Nat × Call) → (Nat → Nat) → List Nat
    | [], _ => []
    | (_, .put k) :: cs, s => 0 :: reads' cs (fun l => if l = k then 1 else s l)
    | (_, .get k) :: cs, s => s k :: reads' cs s

theorem mp_sequential : ∀ m ∈ interleavings mpReader mpWriter, newAOldB m = false := by decide

theorem mp_overlapped : ∃ m ∈ interleavings mpReaderOverlapped mpWriter, newAOldB m = true := by
  decide

end PsyncShared
