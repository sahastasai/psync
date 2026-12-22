# A reader needs the loop proof's dependency in plain terms

## See it how it is
The guide already explained that loop prefixes run ahead and rests stay ordered. It did not name
what must stay equal for that reorder to preserve the loop: a rest cannot write a location read by
a later prefix. The formal model states this as `Independent (r i) (p j)` for `i < j`; the mutant
in `verify/Loops.lean` shows why dropping it changes the result. I added a short guide section with
a two-item schedule and links to the proof map and guarded final-item theorem. This is a reading aid;
no Lean statement or implementation changed.

## See it better than it is
The missing explanation was visible by comparing `book/src/guide/loops.md` with the opening
comment and theorem signatures in `verify/Loops.lean`. Doing that comparison before polishing the
performance narrative would have exposed the proof premise sooner.

## Make it how you see it
When explaining an optimization, put its state-preservation condition next to the schedule it
reorders, show the smallest violating example, and link to the checked theorem. Keep model premises
separate from claims about compiler output and runtime behavior.

### Continuation: the internal proof map (#1682)

**Tested:** exact source signatures distinguish all-pairs value-buffer write/read disjointness
from operation independence (both conflict directions and shared writes). Added the fold,
initialization/use/preservation invariant, two-item counterexample and refusal/fission premise
table to `book/src/internals/loops.md`, and reconciled the inherited guide draft. The cite gate
resolves 11 exact citations; theorem coverage is 519 with zero missing or stale references.
**Construal:** the comparison table explains intended checks; it does not establish a Rust-to-model
proof. No theorem or Rust implementation changed; Prusti and a fresh Lean build are inapplicable
to these prose-only edits. Book build and remaining checks are still pending at this checkpoint.

**Missed:** treating one write/read condition as the whole operation-independence premise would
omit reverse read/write and write/write conflicts. Asking which state representation is being
used caught the ambiguity before commit. Adjacent disjointness is also weaker than all-pairs
independence. Keep the representation and quantified range beside every informal theorem.

Next: consume the book check, retain its evidence, then commit/push the documentation branch.
The governed consult timed out without a finding; no independent review is claimed.

**Missed (book gate):** first full gate built HTML but rejected `#loops`; the heading includes source filenames. Use the generated exact anchor and rerun the unchanged gate. Receipt: trs j261214141619339-2895443-0, exit 1.
