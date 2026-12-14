# A new hand-read model file was not added to the drift manifest

## See it how it is
`verify/loop-runtime.sha256` pins `src/graph_rt.rs` and the hand-read loop models, so an edit to any of them
asks for a review of the model-to-Rust mapping. #1619 added `verify/LoopSlotPool.lean`, a new model of the
same runtime (the free-stack pool), but did not add it to the manifest. An edit to the pool model would
have passed `tests/loop_runtime_drift.rs` unnoticed. I found the gap (#1627) by comparing the manifest
with the runtime proof map. Fix: pin the file and add a fixture mutant that changes its free-stack push,
`sl.set s none, s :: fr` to `sl.set s none, fr`.
Tested: the drift test passes (2/2). With the new pin line removed, the fixture test fails (rc 101), so the pin is load-bearing.

## See it better than it is
A commit that adds a model of `graph_rt.rs` should pin it in the same commit. "Model of the runtime" is
already a row in `docs/research/loops-proof-map.md` §5, so that table and the manifest should agree.

## Make it how you see it
- When adding a §5 row to loops-proof-map.md, add the file to `verify/loop-runtime.sha256` and a fixture mutant.
- Possible gate (not done): fail when a §5 `Loop*.lean` file is missing from the manifest.
  `LoopImpure.lean` is a counterexample, not a refinement, so it would need an explicit exemption.
