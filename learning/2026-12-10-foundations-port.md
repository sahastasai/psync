# Porting a tutorial and its proof boundary

## See it how it is
Sarasvati #539 ports compiler-by-hand (f70a5c8, d024e91, fb188ee) and the proof
promise (c0c60a5) onto GitHub main 8ed68f0. SUMMARY keeps both existing entries.
The example gains a relative timing assertion already exercised by CI. The new
compiler project adds four report examples to the existing report gate.

Tested: mdbook build; 65 pages, zero broken internal links; 59 source files, zero
unnamed; 256 theorem references, zero missing/stale. Executable verification is
queued as trs j261210161828451-3529755-0; it is not a passing result yet.

A governed read-only review identified claims exceeding the model: arbitrary live
APIs, certificate coverage, and the trusted LLBC translation. Inspection of
Cert.check_sound's hind signature, Specs.httpSpec_sound, CharonDrain.schedule_sound
and the certificate reference supports qualifying these claims. The overview and
figure now distinguish modeled equivalence from the bridge to executed Rust and
remove stale numerical counts. No new proof is claimed.

## See it better than it is
Missed: old prose called hind an effect-list equality, while its type requires
that declared independence implies semantic independence. Reading the theorem's
type before porting would have caught the mismatch. A diagram must undergo the
same claim review as its prose; its old counts and unconditional labels drifted.

## Make it how you see it
Keep the existing report checker as a regression gate for the four new examples.
Before merging this port, require green CI on its exact head and read the queued
executable result. Publishing remains gated by existing owner approval (#151).

## CI drift after porting (2026-12-10)
- *As it is:* PR 87's `build` job failed at `check-book-examples.py` (22/26): the ported by-hand chapter's reports predate psync printing spec provenance (`; spec: \`effects(..)\` in the attribute`).
- *Better:* run `check-book-examples.py` locally on every ported chapter that contains reports, not only the link and file gates.
- *Make it so:* updated the 16 report lines; the checker now passes 26/26 locally.
