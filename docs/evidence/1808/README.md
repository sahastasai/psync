# Sarasvati #1808: isolate Vec length framing

## Hear it as it is

The assigned request is “Establish smallest Vec push/length contract, then isolate
borrowed-loop, runtime-call and early-Result framing boundaries with semantic
controls in a new worktree.” Parent: `4f54baa1743e7143355c71cafaf644a85dbbdd88`.
The original emitter and captured replay must remain unchanged.

**Reported baseline:** #1806 length-r1 rejected both head postconditions and the
tail invariant. Its retained sources and logs are in `../1806/length-r1`.
Those results have not been rerun in this activity.

## Reflect

**Construal:** a failed contract in a composite replay does not identify which
boundary loses the property. Define the diagnostic first: with entry length L,
a successful push leaves length L+1, hence at least L. Check a borrowed Vec
without a loop first; add a loop, runtime calls, and an early Result return as
separate factors. Keep overflow checking on. Capacity premises, if required by
the installed standard-library specification, must be explicit and nonvacuous.
A positive result requires a rejected negation and actual observable-state
mutation at the intended obligation. No trusted replacement Vec is allowed.

## Plan and limits

1. Isolated worktree and exact parent/source audit.
2. Smallest borrowed Vec push contract or exact unsupported boundary.
3. One-factor ladder with native state cases and semantic controls if supported.
4. Independent source/receipt checks, learning, and exact continuation.

**Tested:** initialization checks only, recorded in `initial-audit.log`.
No new Prusti result yet; **Lean: missing**. This is diagnostic research, not an
emitted-source refinement, `gen_ok`, termination proof, or verified deliverable.
