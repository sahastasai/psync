# psync side-branch content triage (sarasvati #536), 2026-12-10, against origin/main 6596182

Method (read-only, /mnt/ssrhdd/psync/work; a per-commit line-presence script, run locally):
for each `git cherry origin/main <b>` unique commit, the share of its added lines (stripped, >3 chars) present
(a) in the same file on main, (b) anywhere in main's text files. Then spot checks of file moves and CI steps.
Measured: line presence, not semantics. ">=90%" = landed (residue is later edits); "<35%" with target absent = needs PR.

| branch | commits | presence (file / global) | class | follow-up |
|---|---|---|---|---|
| claude/psync-cpu-tails | 4 | 72-99% / 73-99% | landed (src/tails.rs rewritten later on main) | delete branch |
| claude/psync-book-graphs | 1 | 96% | landed | delete |
| claude/psync-clippy-tests | 1 | 93% | landed | delete |
| claude/psync-loop-footprint | 3 | 62/96/97% | landed (LoopFootprint imported by Charon* modules; book/README residue rewritten) | delete |
| tutorial/reads-hint | 1 | 11% / 82% | landed at moved paths | delete |
| claude/psync-lane | 12 | 0684e3d3 98%; 11 vendored family subtree commits 0-40% | superseded: main has verify/Family.lean (root; LoopLane imports Family), no vendor/family subtree | delete |
| claude/psync-ci-steps | 5 | 0-27% | needs PR: 7 steps absent from main rust.yml (by_hand run, book-graphs.py --check, playground job, threaded --tests --lib, cargo doc -D warnings -W missing_docs, check-book-files.py). Scripts exist on main; examples/graph_suite.rs absent on main (drop that step); playground step uses `node` (switch to bun per owner rule) | rebase onto main, PR, CI |
| claude/psync-rustdoc | 3 | 0-20% | needs PR (no missing_docs gate on main; effects.rs moved to effects/) | port docs, pair with ci-steps docs gate |
| claude/psync-spec-provenance | 1 | 1% / 13% | needs PR, port to psync-graph/src/effects/ (effects.rs split) | port + PR |
| claude/psync-certs-table | 1 | 1% | needs PR (certificates verdict table + theorems.py check) | PR |
| claude/psync-compiler-by-hand | 3 | 0% / 0-20% | needs PR (book/src/internals/by-hand.md absent; main's book/src/by-hand.md is a different chapter, "concurrency by hand") | PR |
| claude/psync-glossary | 1 | 33% | needs PR (about 2/3 of 14 terms missing) | PR |
| claude/psync-audit-exercises | 1 | 0% / 10% | needs PR (book exercises) | batch book-exercises PR |
| claude/psync-contrib-exercises | 1 | 0% / 15% | needs PR | same batch |
| claude/psync-loops-exercises | 1 | 14% / 34% | needs PR | same batch |
| claude/psync-proved-exercises | 1 | 0% / 14% | needs PR | same batch |
| vyasa/202-what-we-prove | 1 | 0% / 5% | needs PR (book/src/promise.md + images/proofs.svg absent) | PR, after checking it against safety/proved.md |

Totals: 5 landed, 1 superseded, 11 need PR. No branch deleted, pushed or PR'd in this pass.
