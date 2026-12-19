import Decoder1737
namespace CharonDecoder1737
open Decoder1737
def body : List Stmt := [(.clear 0), (.clear 2), (.switch (.local 1) [(0, [(.clear 3), (.assign 3 (.use (.copy (.field (.local 1) (some 0) 0)))), (.clear 4), (.assign 4 (.aggregate "Option" 0 [])), (.clear 5), (.clear 6), (.clear 7), (.assign 7 (.use (.copy (.local 3)))), (.assign 6 (.aggregate "Tuple" 0 [(.move 7)])), (.clear 7), (.assign 5 (.aggregate "Option" 1 [(.move 6)])), (.clear 6), (.assign 2 (.aggregate "Tuple" 0 [(.move 4), (.move 5)])), (.clear 5), (.clear 4), (.clear 3)]), (1, [(.clear 8), (.assign 8 (.use (.copy (.field (.local 1) (some 1) 0)))), (.clear 9), (.clear 10), (.clear 11), (.assign 11 (.use (.copy (.local 8)))), (.assign 10 (.aggregate "ResultResidual" 0 [(.move 11)])), (.clear 11), (.assign 9 (.aggregate "Option" 1 [(.move 10)])), (.clear 10), (.clear 12), (.assign 12 (.aggregate "Option" 0 [])), (.assign 2 (.aggregate "Tuple" 0 [(.move 9), (.move 12)])), (.clear 12), (.clear 9), (.clear 8)])]), (.assign 0 (.aggregate "Result" 0 [(.move 2)])), (.clear 2), (.clear 1), .ret]

theorem enc_ok (v : Nat) : run body (inputOk v) = some (outputOk v) := by rfl
theorem enc_err (e : Nat) : run body (inputErr e) = some (outputErr e) := by rfl
end CharonDecoder1737
#print axioms CharonDecoder1737.enc_ok
#print axioms CharonDecoder1737.enc_err
