# Trace a compiler fact without mistaking its key for freshness

## See it how it is

Sarasvati #1928 asks: “Book: explain how psync facts flow from MIR summaries into
macro safety checks.” **Measured:** at base `7b84d57`, the existing compiler and
safety chapters already describe the pipeline, but say stale facts are never
misapplied. `facts::at` checks file, line, column and name; it does not hash helper
bodies or arguments. **Construal:** a concrete producer/consumer trace and a
counterexample to freshness make the existing explanation more useful than a
second general overview.

Added a source map, an explicitly hand-written fact fixture and an expander
exercise to the existing compiler chapter. Corrected the related safety chapter.
The regression in `psync-graph/tests/book_answers.rs` reads the book listing and
fact rows, rather than maintaining another example. **Tested:** at corrective
commit `1c2f596`, trs `j261224074320963-3074261-0` exited 0: 29 book-answer tests,
80 library tests without CLI features, and 105 with CLI features. The complete book
gate passed: 65 pages, 0 broken links, 28 matching reports (one scan), 3 quoted example
outputs, 73 learning entries and 4 CI quotations. The source-file inventory names all
59 files. **Measured:** the job peaked at 0.98 GiB and used 84 CPU-seconds; this is
resource use, not a measured productivity gain. No whole-driver soundness is claimed.

**Tested:** separate mutation job `j261224075818916-3189987-0` exited 0. Changing
the fixture's write to a read, changing its callee name, and removing the unique
quoted provenance phrase each failed with exit 101 inside `facts_flow_walkthrough`.
The chapter was restored byte for byte. All six CI jobs also passed on `1c2f596`;
the final evidence-only commit must pass its own exact-head CI before merging.

## See it better than it is

Ask what the key identifies before calling it validation. Matching a call site
does not establish that its callee still has the effects recorded there.
Separate a consumer test using supplied facts from a fresh MIR analysis and the
driver's check of the resulting rewrite. A governed research consult confirmed
this distinction from `facts.rs`, `Finder::fact` and the CLI's compiler passes.
Its findings were checked against those sources, not treated as acceptance.

**Missed:** the first local run (trs `j261224073236196-2981797-0`, exit101)
passed 28 existing book cases but rejected the new test's expected diagnostic phrase.
I had taken a diagnostic used for some call forms for a universal message.
Reflection question: which structured field states the actual property? The
regression now checks the region's `guessed` array, keeping the opaque effect-edge
assertion and all location/name controls; the book states this precise behavior.
The first mutation wrapper also rejected quiet cargo's punctuation despite the
intended assertion failing; requiring the named test's stdout marker, panic and
exit code made its check independent of progress-line punctuation.

## Make it how you see it

Completed: documentation, test implementation, local book/Rust gates and three
mutation controls. Branch published in [PR 140](https://github.com/sahastasai/psync/pull/140).
Remaining acceptance on #1928: require green CI on the exact final head before
merge and board completion. No production deployment.
The test harness adds no shipped function or verified semantic property;
Prusti/Lean proof acceptance is not claimed for this documentation exercise.
