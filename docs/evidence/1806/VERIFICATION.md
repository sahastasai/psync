# #1806 verification ledger

| Obligation | Status | Evidence |
| --- | --- | --- |
| Scalar mutable-state contract, no requires, overflow ON | Prusti pass | scalar-r3 and scalar-r4 positive logs |
| Scalar negation | rejected as required | asserted expression, no internal error |
| Scalar assignment mutation | rejected as required | first-iteration state invariant; native state mismatch |
| Scalar state-invariant omission | rejected as required | postcondition |
| Full baseline source identity | tested | exact original lib/block comparisons |
| Full true-annotation erasure, status and state | tested | full-r1, native3/3, exact erasure |
| Full true-annotation length postcondition | fail | postcondition might not hold |
| Full old/head and snapshot/head length | fail | postcondition might not hold |
| Full snapshot/tail length | fail | first-iteration invariant might not hold |
| Rust runner correctness | native tooling only | formatted; each job invokes compiled runner, not a formal proof |
| Lean scalar contract / emitted replay refinement | missing | no Lean artifact or source-link proof |
| Independent model review | unavailable | governed consult timed out124 after150s; no verdict |

**Tested:** this bounded investigation establishes the scalar Prusti result and
more precise emitted-copy diagnostic boundaries. Per the two-gate project rule,
this is NOT a fully verified Rust+Lean deliverable. Full replay prusti: fail;
lean: missing. No emitted-loop property, trusted library, termination or gen_ok
closure is claimed. No production/runtime or proof-policy change.

**Tested:** final scalar-r4 also passes the stricter exact-diagnostic gate.
Independent provenance/refusal audits: source-audit.log and refusal-audit.log.
Open length-framing continuation is Sarasvati #1808; not blocked on owner action.
