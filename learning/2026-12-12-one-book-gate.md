# One book gate: links, examples and learning entries (#1206)

## See it how it is
`scripts/check-book.sh` stopped at the link check with 6774 broken links once the Rustdoc and
doc-gen4 API reference was built under `api/`, so the learning heading lint could not be added
after it. I first took every broken link for a book defect. They fell into classes: Rustdoc
source line ranges (`#10-20`), Lean core/Lake/Std pages whose upstream docstrings link into a
tree we do not render, doc-gen4 anchors for auxiliary declarations (`._proof_N`, `._hyg.N`) it
never renders, a missing `api/check/index.html`, and two rustdoc defects from text we do not own.
Fix: parse ranges, skip third-party Lean pages as link *sources* (links into them still checked),
exempt only the auxiliary anchor pattern, write the missing index in `build-site.sh`, and list
the two rustdoc defects in `scripts/book-links-known.txt`, which reports a line once it stops
occurring. 6774 → 0 broken, 14 offline controls, heading lint last in the gate.

## See it better than it is
Counting diagnostics by class before touching the checker would have shown in one pass that no
book page was broken, and saved the first rebuild.

## Make it how you see it
- For a red gate over generated output, group the failures by message and origin first.
- Every exemption gets a passing and a failing control (`scripts/test-book-links.rs`), and an
  allow-list must fail when an entry goes stale.
