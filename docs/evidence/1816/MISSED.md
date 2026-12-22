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

## Resolved path versus invocation spelling (~12:19Z)

**Tested:** restored offline-r2 identity0/negation101 and unchanged before/after
source/tool hashes passed. The following audit failed because it matched the
prusti-driver's symlink spelling; execve used the resolved target-20261222 path.
**Construal:** path spelling was taken for executable identity. Ask whether the
OS resolves the executable path before comparing trace evidence. The corrected
check resolves the expected path and retains the original failed procedure and
trace. This is an audit failure, not a verifier failure or proof of loaded bytes.
