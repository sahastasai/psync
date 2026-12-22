# Missed: scalar-r1, 2026-12-22

**Tested:** scalar-r1 positive compiles, runs its 15 native state cases, but Prusti
rejects `i += 1` with overflow checking enabled. The two explicit invariants
`i <= n` and `i == 0 || *acc == 1` did not establish the anticipated positive.
The assignment mutant fails on the same overflow error, so its rejection is NOT
accepted as semantic mutation evidence. Negation fails its assertion, but cannot
validate a positive contract that has not passed.

**Construal:** I took an ordinary mathematical loop-bound argument for an invariant
accepted by this installed verifier at this annotation point. Question that would
have caught it: what exact relation is available at the arithmetic statement,
and do multiple invariant macros retain both clauses?

Next experiment varies invariant placement and combines clauses in one macro;
all arithmetic checks remain enabled. r1 sources/logs are retained unchanged.
Governed reviewer panini-1806-review timed out (exit124,150s); no review received.
