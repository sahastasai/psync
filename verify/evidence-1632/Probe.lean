import Loops
open Psync
-- The brief's premise is writes (body i) ∩ reads (i+1) = ∅. The mutant's rest r 0 = bump 0
-- writes location 0, and the next prefix p 1 = copy 0 2 reads it: the intersection is {0}.
example : (bump 0).W 0 ∧ (copy 0 2).R 0 := ⟨rfl, rfl⟩
-- Concrete values at location 2 from the all-zero state: sequential 1, prefetched 0.
example : runAll (seqLoop (fun i => if i = 1 then copy 0 2 else skip)
    (fun i => if i = 0 then bump 0 else skip) 2) (fun _ => 0) 2 = 1 := by
  simp [upTo, seqLoop, runAll, copy, bump, skip]
example : runAll (upTo (fun i => if i = 1 then copy 0 2 else skip) 2 ++
    upTo (fun i => if i = 0 then bump 0 else skip) 2) (fun _ => 0) 2 = 0 := by
  simp [upTo, seqLoop, runAll, copy, bump, skip]
#check @prefetch_needs_independence
#print axioms prefetch_needs_independence
#print axioms prefetch_seq
#print axioms prefetch_correct
