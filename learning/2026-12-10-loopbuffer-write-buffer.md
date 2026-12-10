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
