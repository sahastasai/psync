# Gate ledger: guarded replay1833

This is diagnostic infrastructure. No trusted library declaration or proof
exemption is added. Tests do not establish the Rust host program's contracts.

| Deliverable | Prusti | Lean | Scope |
| --- | --- | --- | --- |
| Rust replay orchestrator | missing | missing | filesystem/process/hash observations and guarded admission; tests pending |
| Independent Rust audit | missing | missing | receipt and refusal tests pending |
| Unchanged Vec identity fixture | baseline1816 pass;1833 pending | missing | existing length identity only |
| Unchanged semantic negation | baseline1816 intended fail101;1833 pending | missing | false assertion at src/lib.rs:9:20 |

The existing five executable and fifty local path-source hashes are checked.
This does not attest to all JVM/backend files, Rust toolchain libraries, OS,
registry contents between reads or loaded process images. Cargo's checksum check
and compiled-version comparison have different scopes. No whole-tool proof,
Rust/Lean refinement, scheduling optimality or numerical time saving is claimed.

Retention: failed/partial outputs are left intact. Use a different fresh output
on retry; do not erase another job's files. A queued/running trs job is not a
passing receipt. Exact job IDs and accepted command results belong in README.md.
