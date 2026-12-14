# Physical storage order and abstract completion order

## See it how it is

**Construal:** a reused storage slot changes physical sweep order without
changing its permanent result identity. Sarasvati #1596 drafts a relation with
equal result vectors and permuted active `(result index, input)` pairs, then
step/run/sweep transport. This is a model-to-model bridge, not extracted Rust
semantics. The read-only governed consult supported the relation and named
the remaining physical ownership/readiness obligations; that advice is not
mathematical evidence.

**Proved:** Lean v4.22 accepts `step_transport`, `steps_transport`,
`sweep_transport`, `step_results`, `unpaired_mutant` and `storage_index_mutant`
(trs j261214012425662-2257573-0, exit 0, full `All` build). Standard axioms only.
Two gate attempts failed first: `List.append_of_mem` got a metavariable element
(fixed with an explicit membership `have`), and `lake` was not on PATH under trs
(fixed with the absolute toolchain path). A research-class job sat frozen with no
work done; the batch-class resubmission ran in 28 s.

## See it better than it is

Ask which identities the relation preserves before asking whether order
matters. A permutation of complete pairs preserves multiplicities and bindings;
separate sets of indices and values do not. Matching output examples alone
would miss this distinction.

## Make it how you see it

Proved the relation, transport lemmas and both mutant witnesses. Submit Lean
gates as batch class with an absolute toolchain path. Physical
allocation/refinement against the extracted Rust remains open.
