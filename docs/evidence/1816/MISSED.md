# Missed: a Cargo process exit is not a complete graph snapshot

**Tested:** both before/after check locks contained three packages, even though
the actual run compiled more packages. The assumed observation boundary did not
expose the full formal graph. The smaller question is: at which process boundary
are dependency identities and resolved source paths available? Retain the failed
assumption and move capture to compiler invocation, rather than infer missing
lock entries from source equality.

**Tested:** the canonical Prusti binary was unavailable by the time its identity
was to be hashed. An earlier source commit is not that binary's identity. Capture
executable identity before starting a run and validate it afterwards. This pass
retains the missing identity as a limit; it does not invent one or repair another
worker's tool path.
