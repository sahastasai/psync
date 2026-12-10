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
