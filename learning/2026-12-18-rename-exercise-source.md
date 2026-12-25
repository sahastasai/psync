# Keep a code exercise connected to its regression

## See it how it is

**Measured (source inspection):** at psync main
`79f393869300ab4f6eda3f7c2164b032220ec17c`, contributing/tests exercise 3 named
both rename paths but asserted only the destination edge. Its test was not in
`psync-graph/src/tests.rs`. The analyzer already records both effects in
`effects/finder.rs`; this change adds regression coverage, not a new effect rule.

**Construal:** a statement that an example once passed is weaker than a test CI
runs. The new test checks source and destination edges in both modes. It keeps an
unrelated path ordered by default and expects no edge only with explicit `path_text`. The answer includes that exact test with an mdbook anchor.
These are graph-analysis claims; no filesystem operation runs in this test.

## See it better than it is

Match the assertions to every noun in the exercise. A test called “both paths”
needs to distinguish losing the source effect from losing the destination effect.
Keep runnable answers in the source suite and include them in the book.

## Make it how you see it

Activity sarasvati #1668; code issue sahastasai/psync#108, owned by
vyasa / edf-vyasa-slot2. Run both library feature configurations, then independently
remove each path effect and require the named regression to fail for that path.
Record actual statuses in `docs/research/exercise-audit-1668/README.md`.
Previous audit coverage and a formal proof of the analyzer are outside this step.

**Missed, then tested:** the first regression repeated the old answer's wrong
premise that different literal paths are independent by default. Local TRS
`j261219050515016-2339233-0` and CI run `50448191594` both failed that assertion
(78 passed, 1 failed locally). `Options::default` enables `owned_files`; widening
allows file identities to alias even when their spellings differ. The question
“what options does the helper actually use?” would have caught the assumption.
The repaired exercise compares the default with explicit `path_text`, preserving
the existing alias-protection behavior. No analyzer gate is changed.

**Tested follow-through:** candidate2869914, TRS j261219054624768-2633378-0
exit0:79 no-feature and104 CLI library tests,3 separately rejected compiled
mutants,restored positive,and the complete book gate. CI50450983993 passed all
six jobs at the same head. The replay and logs live beside the audit README.
No production or analyzer proof claim follows from these finite tests.

**Missed, then tested (2026-12-20):** the include added for this answer sat
inside a list item, and the rendered page lost its structure from there on. Every
book check passed. Only an mdbook warning showed it. The question “did I look at
the rendered page, not only the gates?” would have caught it. The block now sits
outside the list, and `check-book.sh` fails on mdbook's unclosed-tag warning. A
negative control on the old page exits1 (TRS `j261220135854908-106774-0`).
The same pass corrected guide/loops answer1: `tags` must be declared a read
before the claimed two-call prefix appears. Two compiled mutants reject the new
regression.

**Construal (remaining loop answers):** an expander report can check which
statements move but cannot count executed requests. Answers 2–4 now have Rust
report regressions from retained fixtures. Exercise 5 uses one fixture for both
analysis and an instrumented execution test, comparing the sequential result and
one request with the rewritten result and 1000 completed requests at bound 16.
The observer counters are deliberate test instrumentation, not a service model
or a new Prusti/Lean proof. Record actual replay results in the audit README.

**Tested/reviewed follow-through (2026-12-20):** candidate398d3b8 passed82+107
analyzer tests and39 graph runtime tests, two compiled negative controls and
full book gate in TRS j261220160703827-1065797-0. A governed source review correctly
separated mock observations from service receipts and highlighted the useful
missing later-hit/no-hit cases. The original question explicitly asked for an
early hit, so its high-severity objection is not a demonstrated defect; the next
candidate nevertheless tests distinct sizes and staggered completion as well.
Browser input failed before page review; retain that limit separately from the
passing automated book gate. No new formal proof is claimed.
