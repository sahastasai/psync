# Exact dirty flag: the least clean flag (#673)

## See it how it is
LoopCounter's cost note said precision depends on `dirty`, but nothing said which flag is best.
Defined `exactDirty g i b s := decide (g i b s ≠ s)`. Proved (Lean, `lake build LoopCounter` rc 0,
axioms `[propext]`): it is `Clean` (`exactDirty_clean`), every `Clean` flag is dirty wherever it is
(`exactDirty_least`), and `exact_prefetch_correct` needs only the start invariant.

## See it better than it is
"Least bumps" is pointwise on (i, b, s); it is not yet a theorem that the guarded run re-reads
fewer prefixes (a run-level count). A real emitter cannot compare whole states; it approximates
`exactDirty` from above (any write-site flag), which `exactDirty_least` says is the only safe side.

## Make it how you see it
Next: count re-reads in `cstep` and prove fewer bumps ⇒ no more re-reads (monotonicity).
