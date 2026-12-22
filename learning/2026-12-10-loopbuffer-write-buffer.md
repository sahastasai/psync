# LoopBuffer: hold the rest's writes until the exit is known (#703)

## See it how it is
`recover` (#700) re-runs a fired item on the state before it, so a runtime that lets the
speculative rest write through must save that state first. LoopBuffer runs the rest on
`view b s` (buffer over base), writes only into `b`, and decides the exit on the untouched `s`.
Silent exit: commit (`view b s`); fired: drop `b`, run `r a ∘ p a` on `s`. One lemma does the work,
`view_bufRun`: committing a buffered run is the run (`frame` covers the unwritten locations). So
`bstep = recover`'s step, `buffered_eq_recover`, and `buffered_correct` from any state. Mutant
`through_breaks`: on `wCfg 1` with stale slot 3 and input 5, write-through then re-run gives 8; buffered gives 5.
Tested: trs j261210192123184-547037-0, `scripts/lean-gate.sh … LoopBuffer` exit 0, 33 axiom reports OK.

## See it better than it is
The first build failed only because `o.frame _ l hw` left the state implicit and Lean could not
see through `view`; give the state explicitly. The write-through mutant needs a nonzero stale slot:
with slot 0 both runs give 5, and the mutant would not show the overwrite.

## Make it how you see it
The buffer is per item. Next: one buffer across a window of items (rests `a..a+m-1` reading
through the shared buffer, discarded from the first fired exit), equal to `recover` on the window.
This is the shape an emitter with a store buffer would use.

## Addendum #730: buffer footprint

- **See it how it is.** #703 proved the buffer correct but said nothing about its size. `bufRun_support` proves an item's buffer has an entry exactly where the item writes, so a runtime needs `|W|` slots. `underbuffer_breaks` (a buffer that keeps only read-and-written locations) loses a write-only location: 0, not 7. Tested: trs j261210194609847-726175-0, lean-gate exit 0.
- **See it better.** State the cost bound alongside the correctness theorem, in the same pass.
- **Make it how you see it.** Each future buffer or guard model ships its footprint lemma and a mutant that under-approximates it.

## Addendum (#732): the buffered loop as a family lane

- **See it as it is.** `bufLane` puts `bstep` into Family's `LaneInv` with steps = iterations. `opLane` needs `Inv = Fresh` (every later prefetch is in the state). The buffered step equals `opSpec` at every state (`bufStep_eq`), so its `Inv` is `True` and `bufLane_correct` needs no `Init`. Mutant `throughLane_breaks`: the write-through step fails `step_ok` (8 vs 5). Two proofs failed at first. `rw` would not match the `match` form of `recover_step`, so I used `exact`, then added the missing `s` argument. `through_breaks`' `let` state could not be inferred as `_`, so I wrote it out.
- **See it better.** If an invariant is `True`, the step is a pointwise refinement. A stronger result needs no premise, and the lane form shows that directly.
- **Make it so.** Compare lanes by their `Inv` when you report them: the weaker the invariant, the fewer runtime obligations.

## Addendum (#739): pipelined items share one buffer

- **See it as it is.** The rewrite issues item `i+1`'s reads before item `i` commits. `bufChain` folds `bufRun` over the items into one buffer that has not been committed. `view_bufChain` proves that committing once equals running the items in order. `bufChain_support` proves that the buffer has entries exactly on `W₁ ∪ … ∪ Wₖ`. Mutant `stale_chain_breaks`: a later item that reads the base copies 0 instead of the earlier write's 7. Every proof passed on the first build, since induction generalizing `b` reduces each step to `view_bufRun`. The only change after that was removing an unused simp argument, which the linter flagged.
- **See it better.** A single-item lemma that holds for an arbitrary starting buffer `b` already contains the pipelined case. Generalizing over the accumulator turns it into a fold lemma.
- **Make it so.** State per-step buffer lemmas for an arbitrary buffer, not the empty one, so chained and in-flight forms follow by induction.

## Addendum #741: pipelined discard

- *As it is:* with per-item layers the question was what a fired exit invalidates. Item `a`'s exit is
  checked on the committed state, which equals the stacked view only because every layer below was
  committed; layers above `a` were speculated over `a`'s discarded write, so they must go too.
  `pipe` = speculate all, scan, drop `≥ a`, recover, re-speculate; `pipe_eq_recover` by induction on
  the item count, the step being `view_bufRun`.
- *Better:* the first build failed only in the concrete mutant (`omega` on a nested `if` state);
  case-split on the `wPre` write location first instead of handing `omega` a function equation.
- *Make it so:* concrete mutants on `wCfg` prove "fresh" by `funext; split` on the written location.

## Addendum #745: documenting the pipelined discard

- *As it is:* the reader chapter (`docs/research/2026-12-09-loops-chapter.md`) stopped at §7a; LoopRecover and LoopBuffer had no entry. §7b now states `scan`'s invariant (committed state = `recover`'s state at `a`; remaining layers speculated over that history), traces `keep_layers_breaks` row by row (6 vs 4), and lists the boundaries: specLayers-built layers only, `k ≤ c.n`, no bounded window, sequential pure model, no Rust refinement (P5 OPEN).
- *Better:* the hand trace is not checked by Lean; only its end values are. Label such tables as hand traces consistent with the theorem, and keep the numbers the theorem states.
- *Make it so:* each future model file gets its chapter section in the same PR as its proofs, with the mutant traced and the boundary list taken from the hypotheses of the theorems.
- *Missed (book pointer):* my first draft of the book section said the rewrite "never runs ahead and then discards", under the title "Models of speculation". `psync-graph/src/loops.rs` already has a `speculate` hint, which lets writes run ahead past an early exit and never undoes them. I had taken the model's word "speculate" for the product's word. The question that caught it: *what does this word already mean in the code?* `rg speculat` on the module before naming the section. The section is now called "stale-prefetch recovery" and contrasts the two.

## Addendum #800: stamp freshness is not semantic silence

### See it how it is

**Proved (Lean4.22):** the new `LoopStampWindow` local commit equals `bstep` under
`SInv` and `a < n`; initialization and bump invalidation preserve the stated epoch
conditions. A missed-bump counterexample gives 1 instead of 5. **Tested:** trs
j261211074821791-1264368-0 exit0, standard axioms only. The existing governed
consult output contained startup output, no completed second opinion; it is not evidence.

**Missed:** the first build (j261211074258732-1224249-0, exit1) let `simp` unfold the
guard before using the concrete silence equation. Rewriting `quiet` first fixed it.
The question that would have caught it: which expression must still be visible for
the known equality to rewrite? A failed declaration printed `sorryAx`; it was not accepted.

### See it better than it is

Separate epoch freshness from silence at the theorem boundary. A fresh write-buffer
window does not prove the prefix is silent; retaining `guardX` makes the limit explicit.

### Make it how you see it

Completed: local lemma, initialization, invalidation, concrete stale-epoch probe,
exact axiom guards and chapter §7c. Next on sarasvati #800: implement the sliding
transition with `Clean` counter maintenance, then prove `stampSlide_eq_recover`.
This remains a model; no runtime or performance claim follows.

### Addendum, 2026-12-11: the sliding transition (sarasvati #800)

**See it how it is.** On a stale stamp, `stampSlide` falls back to exactly `recover`'s
step and re-stamps a fresh window. So the stale branch needs no lemma beyond
`stampWindow_init`, and the fresh branch reuses `slide_eq_recover`'s proof line for
line. The first trs build passed; the second removed unused simp arguments.

**See it better than it is.** If the stale branch is defined to match the reference
semantics, its proof obligation collapses to re-establishing the invariant. Choose
that definition before reaching for a cleverer recovery.

**Make it how you see it.** Fixed-epoch `stampSlide = recover = loop` and the
`slide_ignores_stamp_breaks` mutant are done. Still open: bumps during the run, linked
to `LoopCounter` `Clean`/`CInv`. That needs a model with writes from outside the loop.

### Addendum, 2026-12-11: bumps during the run (sarasvati #822)

**See it how it is.** A previous pass left `LoopStampBump.lean` drafted but never
built. The first trs build compiled the main induction unchanged. Only the mutant failed,
because `h 0 false _` left the write `f` as an unsolved metavariable, so its axiom guard
showed `sorryAx`. Naming `fun _ => now` fixed it. The wrapper also echoed an empty rc
(`${PIPESTATUS[0]}` read after another command) while trs reported exit 0.

**See it better than it is.** A write that bumps the epoch reduces to §7c's stale branch,
so the only new lemma is that `SInv` survives a bump. Applying the write before the stamp
test keeps the proof the same as the fixed-epoch one. In any job wrapper, capture
`rc=$?` right after the checked command and exit with it.

**Make it how you see it.** Done: `stampSlideEnv_eq_recoverEnv` under `Clean e`,
`recoverEnv_none`, and the missed-bump mutant (1 vs 5). Still open: derive the
schedule-level `Clean` from `LoopCounter`'s per-write-site `Clean`/`CInv`.

**Addendum (#830, 2026-12-11).** *See it how it is.* The open item asked for the
schedule's `Clean` to be derived from `LoopCounter`'s per-site `Clean`. Comparing the
two showed a mismatch. `LoopCounter` only requires a step that does not bump to write
nothing. `LoopStampBump` required every write to bump. *See it better.* The proof only
needs `SInv` to survive each write, and an unbumped no-op write keeps it trivially. So the
right hypothesis is `CleanW`, which is weaker (`cleanW_not_clean`). The only failure was
my guessed axiom guard: `[propext]` where the proof uses none. *Make it.* Done:
`CleanW`, `Clean.cleanW`, the main theorem under `CleanW`, and the mutant now refuting
`CleanW`. Still open: state-dependent flags, as in `LoopCounter`'s `d i b s`.

**Addendum (#831, 2026-12-11).** *See it how it is.* The bump flag was a `Bool` per slot,
but `LoopCounter`'s flag `d i b s` reads the state. I changed `Env` to carry
`State → Bool` and `CleanW` to "`d s = false → f s = s`". The proofs carried over almost
unchanged, because they only ever look at one state at a time: `cases hd : d s` replaced
`cases b`. *See it better.* The new witness `cleanW_state_flag` shows the generality is
needed. A clear-location-0 write that bumps only when it changes something meets `CleanW`,
while neither constant flag does. Two misses: the mutant needed its flag given explicitly,
because `_` could not be inferred through `simp`. And I guessed the new guard as `[propext]`,
but `funext` adds `Quot.sound`. *Make it.* Done, trs `j261211103903904-2272772-0`. Next:
build an `Env` from `LoopCounter`'s write sites.

**Addendum (#834, 2026-12-11).** *See it how it is.* To build an `Env` from `LoopCounter`'s
write sites, I needed to import `LoopCounter` and `LoopStampBump` together. The two chains had
never met: `LoopVersion` and `LoopLane` both declare `PsyncLoop.mf/mg`, and both bump files
declare `PsyncLoop.Clean`. I renamed the smaller sides (`vf/vg`, `AllBump`). After that, the
instantiation took a 3-line definition, so `Clean → CleanW` is a 10-line proof, and the
`cstep` correspondence is one `by_cases`. *See it better.* A shared namespace across
independent files hides clashes until some file imports both. A root file importing every
module would surface them as they're introduced. Missed again: I guessed an axiom guard
`[propext]`, but `simp` on `cstep` adds `Quot.sound`. *Make it.* Done, trs
`j261211110128746-2398074-0`. Next: an all-modules import check in the lakefile roots.
