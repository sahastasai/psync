# Per-argument narrowing, proved in Lean (#1316)

## See it how it is
#1278 shipped `writes_args` narrowing with tests and a mutant, but no proof that narrowing loses no
conflict. The question was what to prove: the MIR pass itself is out of reach of
`verify/Schedule.lean`, so the theorem takes "real writes lie in `writes_args`" as a premise and
proves the rest. `narrow_covers`: $W_o \subseteq W \land W_o \subseteq F \implies W_o \subseteq
W \cap F \subseteq W$. `narrow_keeps_conflicts`: if declared footprints cover the real ones and
each call's real writes lie in its $F$, independence of the narrowed footprints (`DeclIndep`)
implies `Independent a b`.

Tested (2026-12-13): `lean verify/Schedule.lean` rc0; `#print axioms` reports no axioms for
either theorem; `scripts/theorems.py --check` rc0 (258 theorems). Mutant: reversing the premise to
`Fa l → a.W l` makes Lean reject the proof (type mismatch at `hFa l ha`, rc1).

## See it better than it is
The mutant fails inside the proof term, which shows the premise's direction is used, but not that
the statement is false without it. A counterexample theorem (one op writing outside $F$, declared
independent after narrowing, really dependent) would show the premise is necessary.

## Make it how you see it
- Add that counterexample as a theorem when next touching `Schedule.lean`.
- Name the unproved premise in the book next to each theorem, as `proved.md` now does.
