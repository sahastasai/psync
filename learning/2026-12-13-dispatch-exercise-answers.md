# A "panics" answer must say what the analysis means by it (#1435)

## See it how it is

I audited the four answers in the dispatch chapter (`book/src/foundations/dispatch.md`) against
the driver and the `summaries` example. Answers 2 and 4 matched the link step and its union over
implementations. Answer 1 was a claim with no test. Answer 3 said `f().unwrap()` "panics". The
driver sets `panics` for `Result::unwrap` (`panicking`, `psync-check/src/driver/calls.rs:127`,
used at `analysis.rs:794`), but that flag means *may* panic: the call panics only on `Err`.

## See it better than it is

The chapter's word and the analysis's flag share a name and differ in modality. A may-analysis
answer should use "may" for every effect it reports, and link the classifier.

## Make it how you see it

- Answer 3 now says "may panic" and names `panicking`.
- The `summaries` example has a test for answer 1: adding `NetStore::checkpoint` makes both the
  fixed point and the memoized summary of `snapshot` equal `{write file state.db, write net}`.
  Under trs (j261213091640996-169259-0) it passes, and a mutant that picks only the first
  implementation of a `dyn` call fails it.
- Next audit: the remaining foundations chapters' answers, each traced to a function or a test.
