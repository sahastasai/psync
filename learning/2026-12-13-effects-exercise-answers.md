# An exercise answer is a claim about the code (#1417)

## See it how it is

I audited the effects chapter (`book/src/foundations/effects.md`) against the repository. The
example, the `hidden` fixture, `Analyzer::summarize` and `component`, and the checked test message
were all there. The `summaries` example prints the chapter's cut-cycle and fixed-point lines. When
`sweep` is added to a scratch copy, it prints the summary that answer 1 gives
(`verify-1417.sh`, run under trs). Answer 4 was wrong. It said that a `Process` effect conflicts
with everything except an environment read. But `conflict` in `psync-check/src/lib.rs` returns
false for `Process` against `State` before it reaches the process arm: a child cannot touch this
process's memory. No test pinned either exemption.

## See it better than it is

An answer in a `<details>` block reads as settled, so nobody checks it. Each answer that names
code behaviour should point at the function and have a test that asserts it.

## Make it how you see it

- Answer 4 now names both exemptions and `conflict`. The `conflicts` test asserts
  process-vs-state, process-vs-env-read (no conflict) and process-vs-env-write (conflict).
- Next audit: answers 3 and 5 of the same chapter, and the other foundations chapters' answers,
  each traced to a function or a test.
