# A quoted psync-scan run, checked like a report (#1896)

## See it how it is
Tested: the contributor's tour showed how to walk one function with `psync-expand`, but not how
to run `psync-scan`, the tool the audit used on whole crates; its only description was the column
table in the tools reference. The first example I drafted used two `Command::new(..).output()?`
calls as the synchronous case and expected a `blocking` line. `psync-scan` printed none: every
process writes the `process` domain, so two processes stay ordered even for different programs
(`psync-expand` shows the edge). The example now uses two `ureq` requests for the reported case
and keeps the two processes as the case that is *not* reported. Also measured: `psync-scan --help`
is read as a file name, and an unreadable file is skipped silently, so the summary's file count
is the only sign. `scripts/check-book-examples.py` now runs `psync-scan` on any quoted run and
fails when none is quoted. Clean run 28 of 28 (1 scan run), rc 0; four mutants (summary count,
summary prefix, kind column, and both selector markers) each exit 1.

## See it better than it is
I assumed "blocks" meant "can overlap". A blocking statement is a candidate; whether two of them
share a level is decided by their effects. Running the tool on the draft before writing the prose
caught it; reading `classify.rs` alone would not have.

## Make it how you see it
- Every quoted tool output in the book is produced by the tool in CI, including `psync-scan`.
- The checker counts the scan runs it checked and fails at zero, so a selector change cannot
  silently drop the example (the #1593 lesson).
