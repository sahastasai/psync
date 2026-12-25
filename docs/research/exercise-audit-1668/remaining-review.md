# Governed source review of candidate 398d3b8

Read-only advisory, exit0; no tests run by child. The following is the review,
not an acceptance verdict.

## Review findings

**High — the runtime test’s “exact exercise shape” claim is narrower than the fixture.** The fixture included in `tests/graph.rs` is the exercise 5 function, but it adds `#[psync::graph]` and binds `Store::head` to a simulated implementation whose every call returns size `101` (`tests/graph.rs:99–108`). That makes the first key big, so the rewritten function starts all 1,000 reads before returning. This checks the stated early-hit scenario and the bound; it does not establish the same request-count behavior for other size distributions or a real service. The docs appropriately call the reads simulated and disclaim real-service effects (`book/src/guide/loops.md:533–540`).

**Medium — request counters count mock method entries and completions, not necessarily requests observed by a service.** `calls` increments at entry to `head`, before its simulated `io` wait; `completed` increments after that wait (`tests/graph.rs:99–105`). Their scope is honest for this mock, and the docs label them test observations. They support “1,000 simulated `head` calls started/completed” and peak in-flight work; they don’t establish that a real remote service received or completed 1,000 requests.

**Medium — the analysis test checks the plan, not the return behavior.** `loop_exercise_return_keeps_the_read_prefix` asserts the fixture is rewritten with `meta = head()` and bound 16 (`psync-graph/src/tests.rs:1581–1588`). The runtime test checks the return value for the synthetic all-101 case, but doesn’t exercise a later first-big item or no-big-item case. Thus the checked cases don’t distinguish whether return replay selects the first qualifying result across varying inputs.

**Low — “all 1000 requests run” depends on all prefix futures completing successfully.** The mock `head` cannot fail (`tests/graph.rs:99–105`), while the prose says “all 1000 `head` requests run” without stating that assumption (`book/src/guide/loops.md:524–529`). The fixture itself has no `Result` or `?`, so this matches its shape; the broader claim should be read as applying to that infallible exercise, not to a fallible variant.

The tests do distinguish the primary claims they encode: exercise 1’s undeclared versus declared read and exact prefetch list (`psync-graph/src/tests.rs:1513–1545`), exercises 2–4’s expected report fields and reasons (`:1548–1579`), and exercise 5’s transformed prefix/bound plus the runtime early-hit call counts and peak (`:1581–1588`, `tests/graph.rs:120–136`). I did not run builds or tests, and this is analysis of the requested commit snapshot only.


## Parent disposition

**Construal:** the high severity overstates the original scenario: the question
explicitly makes the first item big and the book already labels simulated reads.
The counters measure mock method entry/completion, not server receipts.
The useful replay-selection gap is addressed in the next candidate by distinct
qualifying sizes, staggered completion, first big index0/index517/none. The book
now states that the count assumes completion without panic. Production analyzer
and runtime are unchanged. No general service/proof claim follows.
