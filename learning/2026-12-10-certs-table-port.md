# Porting the certificate-number check onto a rewritten page

## See it how it is
Side branch `claude/psync-certs-table` (2af019c) did two things: it corrected the "What this
changed" table in `book/src/safety/certificates.md`, and it made `scripts/theorems.py --check`
fail wherever the book pairs a certificate number with the wrong function ("cN (`f`)",
"cN, `f`", "`f`, cN") or names a `cN_*` theorem no generated file defines.
Cherry-picked onto main f0a10a2, the page conflicted: main had already rewritten that table with
its own numbering (c40 kept as an unused number). Main's page is the newer truth, so the port
keeps it unchanged and takes only the check.

Tested on f0a10a2: `theorems.py --check` exits 0 on main's page (256 theorems, 0 stale certificate
references). Two mutants are caught: pairing c52 with `two_gets` (Certs.lean says `committed`) and
naming `c99_ok`.

## See it better than it is
The table had to be fixed by hand twice, once on the side branch and again on main, because
nothing tied the numbers to `Certs.lean`. If the check had landed first, main's rewrite would have
been checked as it was written.

## Make it how you see it
When a branch carries both a content fix and a gate, land the gate first, even if the content
conflicts. The gate then checks whichever content wins.
