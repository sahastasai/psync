# Proof-map §5 pin gate (#1629)
1. *See it how it is:* #1627 found LoopSlotPool.lean unpinned; nothing tied the §5 table to the drift manifest. Added `every_runtime_bridge_model_is_pinned` in tests/loop_runtime_drift.rs: it parses §5 rows (LoopImpure exempt) and requires each in verify/loop-runtime.sha256; in-test mutants drop each manifest row and must be caught.
2. *See it better:* derive the manifest's model list from the map at the outset.
3. *Make it so:* new §5 rows now fail CI until pinned (tested: adding an unpinned row fails, rc101).
