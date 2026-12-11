# Link checks need pages and negative controls

## See it how it is

Sarasvati #864 followed a source-link audit (#862). Inspection at d8707e3 found
that `scripts/check-book-links.py` already checks rendered HTML files and fragment
IDs in CI. Porting the audit's Markdown regex would duplicate a weaker parser.
The existing gate did, however, accept missing and empty build directories because
its universal check ran over zero pages. It now rejects those inputs, including a
build containing only the intentionally excluded print page.

## See it better than it is

First inspect the existing gate and its caller. A clean book alone cannot show
whether a gate still detects broken links. Use independent fixture inputs with
both valid and deliberately invalid links and assert exit codes and diagnostics.

## Make it how you see it

The Rust fixture harness `scripts/test-book-links.rs` runs the existing checker
on isolated temporary books. CI runs it before checking the actual mdBook build.
Controls cover relative links, images, external URLs, existing-page wrong anchors,
missing pages, root and escaping links, API fallback and built API fragments,
and missing/empty/print-only builds. These are executable tests, not formal proofs:
Prusti and Lean proofs for the subprocess fixture harness are missing. No compiler,
runtime, scheduling or theorem semantics changed. The harness tests the checker;
the actual built-book pass remains a separate gate.
