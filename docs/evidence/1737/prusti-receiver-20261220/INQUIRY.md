# Mutable receiver isolation (#1737)
Request: "Isolate supported mutable-receiver trait-spec/quantifier pattern in Prusti."
Baseline: bf947e2; r1-r6 iterator specs unsupported, not false semantics.
Construal: mutable receivers themselves may be supported while nested closures or impl extern-spec substitution lose the impure spec context.
Check: first inherent and trait read/bump clients, then extern iterator length, match and quantified tail separately. Require positive exit0, overflowON and semantic negation rejection. Never infer replay correctness from this toy.
Missed: choose has no board schedule, so automatic governed consult selection is unavailable; no raw client or quota change attempted. Existing governed advice remains historical and unproved.
