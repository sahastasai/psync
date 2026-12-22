# A write counter removes the read-set premise (board #538)

## See it how it is
`LoopVersion` proved the stamp guard correct only under `Covers σ f` (equal stamps ⇒ equal
prefixes), a read-set analysis the emitter would have to prove. A stamp that is a function of the
state cannot express "every write bumps it", so the version-counter design was not covered.
Solved by carrying the counter in the world (`LoopCounter`): the invariant is "every buffered
stamp ≤ v, and stamp = v ⇒ value is current"; a dirty step bumps v, so no stamp equals it.
The emitter's obligation becomes `Clean` (a step reported clean writes nothing), local per write site.

## See it better than it is
The construal "a version counter covers the read set" in `LoopVersion`'s scope note should have
been checked against the type of `σ` at the time; the gap was visible in the signature.

## Make it how you see it
State emitter obligations as properties of single write sites where possible; the P5 Rust check
for the counter design is "every write site bumps the counter", testable by a mutant that drops one bump.


## #676: count the rejected stamps (partial)

### See it how it is
The request is "re-read count is monotone in the dirty flag". Fewer bumps alone do not
establish fewer re-reads: the two trajectories must use equal body inputs. Added `reread`
(active iteration with a rejected stamp) and `rereads` (sum along the actual `cstep` run).
**Proved:** `reread_mono` compares costs for a shared buffer whose stamp is below the
smaller counter; `cstep_counter_mono` compares next counters for pointwise ordered flags
and equal states with valid prefetches. The latter needs `CInv`, not `Clean`, at this single
step. **Tested:** `trs` job j261210174656163-4119972-0 ran
`bash scripts/lean-gate.sh /tmp/panini676-lean.log LoopCounter`, exit 0; 12 axiom reports
passed the existing allowlist. No cumulative monotonicity claim yet.

### See it better than it is
Ask "what aligns the two inputs?" before comparing flag values. Numeric counter order
alone cannot align arbitrary states; the existing `Clean` correctness theorem supplies it.
The shared buffer and lower-bound invariant also matter: without stamp ≤ smaller counter,
a stale stamp there could equal the larger counter.

### Make it how you see it
Completed the actual-run cost model and both one-step lemmas. Continue Sarasvati #676
with simultaneous induction on counter order and cumulative cost order, preserving the
shared immutable buffer and using `counter_prefetch_correct` for state equality. Then
derive the `exactDirty` corollary and check boundary examples; `never_bump_breaks`
already supplies the invalid-small-flag correctness mutant. No emitter behavior changed.

## #676: cumulative re-reads (done)

### See it how it is
**Proved** `rereads_mono`: for clean flags `d₁ ⊆ d₂` and a start with `CInv`,
`rereads d₁ k w ≤ rereads d₂ k w` for every `k`; `exactDirty_rereads_least` follows. The
induction needs no simultaneous cost invariant: `run_buf` (a step never touches the buffer),
`counter_prefetch_correct` (both states equal the spec's) and `run_counter_mono` reduce each
added term to `reread_mono`. **Tested:** a `decide` example on the mutant loop gives one
re-read for both the exact and the always-bump flag. Lean gate exit 0, 15 axiom reports.

### See it better than it is
The planned "simultaneous induction" was more than needed: once the shared parts (state,
buffer) are separate lemmas, counter order alone carries through, and cost is a sum of
pointwise comparisons. A `decide` on `exactDirty` over `Bool → Nat` needed a local
`DecidableEq` instance; the statement, not only the proof, elaborates it.

### Make it how you see it
Split invariants into "equal across runs" and "ordered across runs" lemmas before inducting.
No emitter behavior changed; the emitted Rust remains P5.
