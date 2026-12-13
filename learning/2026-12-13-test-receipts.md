# Test receipts: one status per command, a clean tree as its own claim (#1386)

## See it how it is
Tested: the #1354 verification log printed an empty `RC_LIB=`, so it could not show which
`psync-graph` build had passed; the #1369 rerun captured `RC_NOFEAT`, `RC_CLI` and `RC_CHECK`
separately (trs `j261213040936230-2107714-0`: 77, 102 and 12+15 tests, all rc 0). The fixture
tests also left untracked `Cargo.lock` files that made a tested tree look dirty until #1358
ignored them. The testing chapter explained both feature builds but not what a contributor's
"tests pass" report must contain. It now defines a receipt (revision, each command, its own
status), separates it from a clean tree, and shows a script that keeps every status.
`scripts/check-test-docs.py` checks that the chapter quotes both CI commands and the
`.gitignore` rule exactly. Each of three mutants (CI, `.gitignore`, chapter) makes it exit 1.

## See it better than it is
The verification script should have printed each status by name from the first run. An empty
variable in a log is a missing claim, not a passing one.

## Make it how you see it
- Verification scripts name each status (`nofeat=0 cli=0 check=0`) and end on their conjunction.
- When a chapter quotes CI or a config file, a gate compares the quotation with its source.
