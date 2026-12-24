# P3 loops: a map of the proofs

**What a loop prefetch is.** psync rewrites a `for` loop so that an item's
*prefix* (the reads it awaits first) runs before the item's body would
have run it. That is correct when no earlier body writes what a later prefix
read, or when a guard notices that it did and discards the prefetched value.
The 31 `verify/Loop*.lean` files prove this in layers. Read them in the order
below. Each one imports only files listed above it, or names the later file
in its row (`LoopGuard.lean` ← `LoopPerm.lean`).

## 1. The model and its premise
| File | Proves |
|---|---|
| `Loops.lean` (← Exits) | All-at-entry prefix prefetch equals the sequential fold, given the footprint premise |
| `LoopMutant.lean` | Shared verdict lemmas: a pinned mutant value differs from the loop's |
| `LoopLane.lean` (← Family, Loops) | The prefetch as a family Lane: the steps are iterations, and `LaneInv` = "prefetched value = state at use" |
| `LoopAdjacent.lean` | The BRIEF's adjacent premise `writes(i) ∩ reads(i+1) = ∅` is too weak for all-ahead prefetch (counterexample); it suffices for depth one |

## 2. Depth-one pipeline (the BRIEF's schedule)
| File | Proves |
|---|---|
| `LoopPipe.lean` | Issue `read (i+1)` before `body i`; correct under the adjacent premise |
| `LoopPipeIssue.lean` | Issue only when `i+1 < n`, so nothing reads past the loop |
| `LoopPipeGuard.lean` | Conflict guard at use replaces the premise |
| `LoopPipeDepth.lean` | Depth d: issue `read (i+d)` before `body i`; correct when `W i ∩ R j = ∅` for `i < j ≤ i+d`; `d = 1` is `pipeStep`; mutant: adjacent holds, window clash, runs differ |
| `LoopPipeExit.lean` (← Exits) | That guard is an Exits exit; silent replay commits |
| `LoopPipeDepthExit.lean` (← Exits) | Depth d guarded: a window clash replays the window (`gd_correct`, no `win`); `win` is the never-firing guard; the clash is an Exits exit and a silent replay commits (`depth_exits_commit`); mutant: tight guard exits at item 0 |

## 3. Guards: speculation kept only if checked
| File | Proves |
|---|---|
| `LoopGuard.lean` (← LoopPerm, §5) | Recompute-at-use guard; no premise needed when no exit fires |
| `LoopRecover.lean` | After a fired exit, discard and re-run from the prior state |
| `LoopBuffer.lean` | Write-buffered speculation, so no saved state is needed |
| `LoopVersion.lean` | Cheap guard: compare a version stamp (needs `Covers`) |
| `LoopCounter.lean` | A write counter as the stamp discharges `Covers` |
| `LoopStampWindow.lean` | Stamped-window commit; sliding window = `recover` = loop (`stampSlide_eq_recover`, `stampSlide_correct`) |
| `LoopStampBump.lean` | Correct even when foreign writes bump the epoch mid-run |
| `LoopStampCounter.lean` | Foreign writes from the counter's own write sites |

## 4. Certificates (what `psync-cert` emits)
| File | Proves |
|---|---|
| `LoopCert.lean` (← Cert) | Loop certificate format and its decidable checker |
| `LoopRegion.lean` (← Lane) | A certified prefetched loop is a step of psync's lane |
| `LoopFootprint.lean` (← Footprint) | The `hind` premise decided on real statements |

## 5. Runtime bridge (`join_all_bounded`, `src/graph_rt.rs`)
| File | Proves |
|---|---|
| `LoopSlots.lean` | Slot `j` holds input `j`'s output, whatever the completion order |
| `LoopPerm.lean` | Any completion order is an interleaving |
| `LoopBridge.lean` | The runtime trace is a permutation, as `LoopPerm.lean` needs |
| `LoopBound.lean` | The admission bound refines the slot model |
| `LoopPoll.lean` | One `pollStep_sim` step refines `LoopSlots.Steps` (R1); `pollSteps_sim` runs them |
| `LoopImpure.lean` | The purity premise is load-bearing (R2 counterexample) |
| `LoopPanic.lean` | A panic gives the sequential loop's first panic (R3) |
| `LoopReplay.lean` | `opLane`'s `Init` from the final vector (`poll_final`) |
| `LoopSlotOrder.lean` | The order of the active entries does not matter: under `Rel` (equal results, active list a permutation) every step and run transports (`step_transport`, `steps_transport`), so a sweep in physical order matches any abstract order (`sweep_transport`); mutants: permuting indices and inputs separately (`unpaired_mutant`) or keying results by storage index (`storage_index_mutant`) breaks it |
| `LoopSlotPool.lean` | The Rust pool with a free stack (#1619) simulates the slot steps under `Pool.FreeOk`: `run_sim` from `Pool.init` (`init_freeOk` holds at the empty pool, so no assumption); `push_live_mutant` shows a push without clear breaks `FreeOk`; the readiness sweep is a fold of completions (`sweep_steps`, `sweep_sim`, #1621) |

## Open limits (stated in the files)
- Depth-d pipeline: both the premise form (`LoopPipeDepth`) and the guarded form
  (`LoopPipeDepthExit`) are proved. A hardware comparator meeting `clash_sound` is assumed.
- Stamped window: sliding (`stampSlide_eq_recover`), mid-run bumps
  (`stampSlideEnv_eq_recoverEnv`) and the counter's write sites (`stampSlide_counter_eq`)
  are proved, under `CleanW` (from `Clean` for counter sites); the mutants show the bump is load-bearing.
- Model to Rust links are refinement lemmas over a model of `graph_rt.rs`,
  read by hand. That link is a construal, not extracted code. The
  [runtime boundary](loop-runtime-boundary.md) records the reusable-slot/order gap
  and the source/model drift gate; freshness does not establish refinement.
