import Loops
open Psync
-- Must FAIL: claims prefetched value equals the sequential one (1).
example : runAll (upTo (fun i => if i = 1 then copy 0 2 else skip) 2 ++
    upTo (fun i => if i = 0 then bump 0 else skip) 2) (fun _ => 0) 2 = 1 := by
  simp [upTo, runAll, copy, bump, skip]
