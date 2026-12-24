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
fact rows, rather than maintaining another example. Verification is pending in
this initial checkpoint; no test result or whole-driver soundness is claimed.

## See it better than it is

Ask what the key identifies before calling it validation. Matching a call site
does not establish that its callee still has the effects recorded there.
Separate a consumer test using supplied facts from a fresh MIR analysis and the
driver's check of the resulting rewrite. A governed research consult confirmed
this distinction from `facts.rs`, `Finder::fact` and the CLI's compiler passes.
Its findings were checked against those sources, not treated as acceptance.

**Missed:** the first local run (trs `j261224073236196-2981797-0`, exit101)
passed28existing book cases but rejected the new test's expected diagnostic phrase.
I had taken a diagnostic used for some call forms for a universal message.
Reflection question: which structured field states the actual property? The
regression now checks the region's `guessed` array, keeping the opaque effect-edge
assertion and all location/name controls; the book states this precise behavior.

## Make it how you see it

Completed: documentation and test implementation. Next on #1928: run the book
gates and targeted Rust tests, record actual results here, publish the branch,
and require green CI on the exact head before merge. No production deployment.
The test harness adds no shipped function or verified semantic property;
Prusti/Lean proof acceptance is not claimed for this documentation exercise.
