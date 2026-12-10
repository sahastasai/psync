# Lean roots built but not named in verify/README.md (board #530)

## See it how it is
The README claims to explain the machine-checked parts, but nothing checked it against
`lakefile.lean`. A new gate, `scripts/check-verify-docs.sh`, found five of 27 roots never named
as files: Tutorial, Conflict, Shared, Snapshot, CharonDrain. Each now has a line taken from its own
header. Tested: the gate exits 0; with a root deleted from the README it exits 1; with a lakefile
that has no roots it exits 2. Missed: the first draft put backticks inside a double-quoted grep
pattern, and the shell ran them as command substitution. The gate failed closed (every root
reported), so the bug showed at once. Pattern quoting was the cause.

## See it better than it is
A docs check belongs next to the build target that adds the file. Then a root and its README line
arrive in the same commit, and nobody has to audit them afterwards.

## Make it how you see it
CI runs the gate after the axiom check. When a lane adds a root, the build fails until it is
documented. Open: the gate checks that a root is named, not that its line is accurate.
