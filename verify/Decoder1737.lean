/-! A deliberately small, fallible value semantics for the decoder's Charon fragment.
No calls, loops, references, arithmetic or external-function assumptions are admitted.
The Rust/Charon/translation correspondence remains a separate trust boundary.
-/
namespace Decoder1737

inductive Val where
  | scalar : Nat → Val
  | adt : String → Nat → List Val → Val
  deriving Repr

inductive Place where
  | local : Nat → Place
  | field : Place → Option Nat → Nat → Place
  deriving Repr

inductive Operand where
  | copy : Place → Operand
  | move : Nat → Operand
  deriving Repr

inductive Expr where
  | use : Operand → Expr
  | aggregate : String → Nat → List Operand → Expr
  deriving Repr

inductive Stmt where
  | clear : Nat → Stmt
  | assign : Nat → Expr → Stmt
  | switch : Place → List (Nat × List Stmt) → Stmt
  | ret : Stmt
  deriving Repr

abbrev Mem := Nat → Option Val

def put (m : Mem) (k : Nat) (v : Option Val) : Mem :=
  fun j => if j = k then v else m j

def read (m : Mem) : Place → Option Val
  | .local k => m k
  | .field p expected k => do
    let .adt _ variant fields ← read m p | none
    if expected.isSome && expected != some variant then none else fields[k]?

def operand (m : Mem) : Operand → Option (Val × Mem)
  | .copy p => do return (← read m p, m)
  | .move k => do return (← m k, put m k none)

def operands (m : Mem) : List Operand → Option (List Val × Mem)
  | [] => some ([], m)
  | a :: rest => do
    let (v, m) ← operand m a
    let (vs, m) ← operands m rest
    return (v :: vs, m)

def expr (m : Mem) : Expr → Option (Val × Mem)
  | .use a => operand m a
  | .aggregate name tag args => do
    let (vs, m) ← operands m args
    return (.adt name tag vs, m)

def exec : Nat → List Stmt → Mem → Option (Mem × Bool)
  | 0, _, _ => none
  | _ + 1, [], m => some (m, false)
  | fuel + 1, s :: rest, m => do
    match s with
    | .clear k => exec fuel rest (put m k none)
    | .assign k e =>
      let (v, m) ← expr m e
      exec fuel rest (put m k (some v))
    | .ret => some (m, true)
    | .switch p branches =>
      let .adt _ variant _ ← read m p | none
      let (_, body) ← branches.find? (fun b => b.1 == variant)
      let (m, returned) ← exec fuel body m
      if returned then some (m, true) else exec fuel rest m

def run (body : List Stmt) (input : Val) : Option Val := do
  let (m, returned) ← exec 100 body (put (fun _ => none) 1 (some input))
  if returned then m 0 else none

def inputOk (v : Nat) : Val := .adt "Result" 0 [.scalar v]
def inputErr (e : Nat) : Val := .adt "Result" 1 [.scalar e]
def outputOk (v : Nat) : Val :=
  .adt "Result" 0 [.adt "Tuple" 0 [
    .adt "Option" 0 [], .adt "Option" 1 [.adt "Tuple" 0 [.scalar v]]]]
def outputErr (e : Nat) : Val :=
  .adt "Result" 0 [.adt "Tuple" 0 [
    .adt "Option" 1 [.adt "ResultResidual" 0 [.scalar e]], .adt "Option" 0 []]]

end Decoder1737
