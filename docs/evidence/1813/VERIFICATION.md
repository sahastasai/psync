# #1813 verification ledger

| Component | Status | Evidence / limit |
| --- | --- | --- |
| Owned identity return | Prusti pass | No precondition; identity0; negated local assertion101 |
| Owned identity local snapshot | Prusti pass | identity_snapshot0 |
| Owned push return / scalar-bound return | Prusti fail | Both postcondition101 |
| Owned push local snapshot | Prusti fail | Assertion101; no old/return contract present |
| Reset semantic control | Intended rejection | Postcondition101, native length-decrease witness |
| Native state | Tested | Six fixtures x9 states, one reset failure witness |
| Actual installed push contract | Inspected | Retained full generated Viper; bodyless call with permissions/inhabitedness, no length relation |
| Independent receipt audit | Tested | Seven sources/native/formal outcomes;26 corrupt-receipt refusals |
| Evidence refusals | Tested | Existing/unsafe/empty run names rejected; saved summary unchanged |
| Runner/audit tooling | Native tooling | Rust; no Prusti proof of the materializers |
| Lean / actual-source refinement / gen_ok | Missing | No Lean change or verified original replay |
| Model review | Unavailable | Governed consult timeout124, no verdict |
| Frozen dependencies | Not established | Separate native/formal final locks still omit formal-only log dependencies |

Generated .vpr files are raw tool evidence, including original whitespace. Do not
normalize them to make authored-source whitespace checks pass. Hashes retain bytes.
A diagnostic gate exit0 is not a positive push proof. No new trusted function or
library replacement is introduced. Installed Vec extern specs already have trusted
len/as_slice: the copied file records existing trust, not an added project boundary.
