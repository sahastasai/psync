# Glossary

**Access path.** A variable followed by fields, such as `self.groups`. Reads and writes are
tracked per path. Two paths overlap when one is a prefix of the other.

**AST.** Abstract syntax tree: the program as a tree that follows Rust's grammar. Macros see it through `syn`. See [Syntax trees](../foundations/syntax-trees.md).

**Barrier.** A statement that stays exactly in place and splits its block into regions. Examples are
a held lock, a sleep, a clock read, `#[psync::seq]`, an exit hidden in a macro, a `select!` or
`join!`, and the block's value.

**Basic block.** A run of MIR statements with one entry and one exit, ended by a *terminator* (`goto`, `switchInt`, `Call`, `return`, ...). See [Inside rustc](../foundations/rustc.md).

**Bound.** The maximum number of a loop's prefixes in flight at once (`bound = N`, default 16).
Nested loops multiply their bounds.

**Cancellation.** Dropping a future before it finishes (a timeout, the losing branch of a `select!`).
It stops every chain in flight at once. See [Cancellation](../guide/exits.md#cancellation-timeouts-and-select).

**Certificate.** What psync claims about one region: each statement's places and the levels of chains it chose. A Lean checker, proven sound, accepts or rejects it. See [Certified schedules](../safety/certificates.md).

**Chain.** Nodes fused into one sequential future, where keeping them apart would let nothing
start sooner (usually: each waits only for the one before it, and nothing else waits for that
one). A chain starts its next node as soon as its previous one finishes, whatever the other chains
are doing. The exact rule is in [Chain fusion](../internals/schedule.md#chain-fusion).

**Class-hierarchy analysis (CHA).** Resolving a call through `dyn` or a generic to every implementation of the trait method in the program. psync does it at link time, over the whole build. See [Dynamic dispatch](../foundations/dispatch.md).

**Classified (call).** A call psync knows the effect of: from its verb, a spec, a declaration, or the compiler's facts. An *unclassified* call is an ordered write to anything. See [Side effects](../safety/effects.md).

**Closed world.** The assumption that the analysed build contains every implementation that can run. Facts hold for the build they were computed in.

**Commutativity specification.** Which requests to a server commute: in either order, the server ends in the same state and each gets the same response. psync's schedules are proven correct relative to one; psync's built-in rule is one. See [the outside world](../safety/world.md).

**Conflict.** Two effects that must keep their order: one writes, they are in the same domain, and their targets may be the same.

**Coroutine.** The state machine an `async fn` or block compiles to. Each `.await` is a point where it can suspend.

**Critical path.** The longest chain of costs that must happen one after another. In a prediction, each level's slowest chain is on it. See [Predicting the speedup](../guide/predicting.md).

**`DefId`, `DefPathHash`.** rustc's name for a definition within one compilation, and a stable hash of its path that is the same in every compilation. Summary files use the hash.

**Dilution.** The speedup lost because the overlapped part is a small share of the whole command's time. See [The audit](../phase2/audit.md).

**Edge.** `a -> b`: `b` must wait for `a`. The reasons are data flow, rebinding, shadowing, a
conflicting write, or effect order.

**Effect.** An ordinary statement that is not a binding of an awaited or pure value. Effects never
change order relative to each other. (The [side-effects chapter](../safety/effects.md) also uses
the word for file-system, network and process operations.)

**Exit slot.** A variable in which a chain records a `?` residual, a `return` value, or which
`break`/`continue` it took. The slot is replayed after the join, in program order.

**Fact.** What the compiler knows about one call in a `#[psync::graph]` function, written by
`cargo psync build` for the macro to read on the next build: the call's effects and their
targets, whether it may panic, and whether some callee was opaque
([Compiler facts](../safety/facts.md)). The macro uses it in place of the call's name.

**Finding.** One report of `cargo psync check`: a severity, a kind (`conflict`, `speculative-write`, ..), the function, a span and a message. See [Adding a check](../contributing/check.md).

**Fission.** Splitting a loop into a plain first loop, which updates carried state for every item,
and a prefetched second loop.

**Fixed point.** The solution of equations that define a set in terms of itself (liveness, summaries of recursive functions), found by iterating until nothing changes.

**Flattening.** Turning a loop directly inside a loop into one loop over pairs, so the inner work of every outer item can be prefetched together. See [Loop rewriting](../internals/loops.md#flattening).

**Footprint.** The places a statement may read and write, as a certificate states them. See [Certified schedules](../safety/certificates.md).

**Fresh binding.** A `#[psync::fresh]` `let` whose initializer every concurrent chain evaluates
again.

**Gate.** A comparison of two targets when the function runs (file paths, URLs, Redis keys):
two chains whose targets may overlap run concurrently if they turn out not to, and in order if
they do. Files are compared by identity, not by how their paths are spelled. A gate compares at
least one pair ([Paths compared at run time](../internals/schedule.md#paths-compared-at-run-time)).

**Guard.** An `if` around awaited work in a loop or block. Its work runs ahead only when the
condition holds. An *inverted* guard is an early `continue`/`break`/`return` whose negation guards
the awaited work after it.

**HIR, THIR, MIR.** rustc's forms after macro expansion: the desugared program (HIR), with every expression typed and every method call resolved (THIR), and as a control-flow graph of simple statements (MIR). `psync-driver` reads MIR.

**Hoisting.** Moving an await out of a larger statement (scrutinee, argument, receiver, branch,
tail) into its own binding, while keeping evaluation order.

**Identity (of a file).** What the operating system says a file is: its device and inode, and
its resolved path. A symlink and its target have one identity; two spellings of one file, one
identity ([Owned files](../internals/schedule.md#owned-files-files-not-spellings)).

**Join.** The point where a level's chains are polled together until all have finished
(`poll_fn` over each chain's `MaybeDone`); their bindings are handed back after it
([Generated code](../internals/codegen.md#the-join)).

**Labelled transition system.** A model of a server: each request (the label) takes its state to a new state and a response. Reads that change state are ordinary transitions.

**Level.** A set of chains joined together. Each level waits for the one before it.

**Link step.** Joining every crate's summaries after compilation, and resolving `dyn` calls over the whole build. See [From MIR to summaries across crates](../internals/compiler.md).

**Marker.** The `maybe_done_at::<..>`, `job_at::<..>`, `over_at::<..>` and
`gated_by::<ON, PAIRS>()` calls in generated code, whose const parameters record what the macro
assumed (level, order, exits, `speculate`, `independent`, the chain a gate waits on), so that
`cargo psync check` can read them from MIR. They cost nothing at run time.

**Node.** A statement psync may move: a binding, an awaited statement, or an effect.

**Observed state.** State measured on purpose, such as a test's counter: marked
`#[psync::observed]` or `observe(..)`, it orders nothing, and certificates prove schedules "but
for" it ([Observed state](../safety/certificates.md#observed-state)).

**Opaque.** A summary with a callee the driver could not see through (a function pointer, a `dyn` trait of another crate). The macro then keeps its name-based guess as well.

**Ordered write.** A write that keeps its place among the other operations on its resource, even against another ordered write. See [Side effects](../safety/effects.md).

**Passed (effect).** An effect whose target is exactly what a call passes to the callee, not a
path the callee names itself. With the compiler's facts, a gate compares it, keyed on the call's
argument ([From MIR to summaries](../internals/compiler.md#facts-back-to-the-macro)).

**Phase I, Phase II.** Phase I is concurrency for async code: awaits overlap in one task. Phase II is concurrency for synchronous code: blocking statements run on threads. See [Phase II design](../phase2/design.md).

**Prediction.** psync's schedule replayed over the costs a trace measured, before the rewrite runs. See [Predicting the speedup](../guide/predicting.md).

**Prefetch.** Running the awaited prefix of every loop iteration ahead, at most `bound` at a time,
before running the rest of each body in order.

**Prefix.** The leading statements of a loop body that touch only per-iteration data and may run
ahead.

**Premise.** An assumption stated by name, so that a report can say where it is relied on: P11a
(no other client depends on the order of your calls on a service), and `files = "distinct"`
(differently spelled paths are different files). `consistency = "strict"` refuses both.

**Region.** A run of nodes between barriers. Each region gets its own graph and schedule.

**Release level.** The level after which a chain's exits are replayed and its bindings handed
back. It is the chain's own level, or later, if an earlier statement in program order runs in a
later level ([Levels](../internals/schedule.md#levels)).

**Resource.** Something outside the function that calls act on: a file, a service, a database, a queue. See [Resource specs](../guide/specs.md).

**Spec.** A declaration of what one method of a resource does to it: reads, writes, or writes in an order that matters. It replaces the guess from the method's name. See [Resource specs](../guide/specs.md).

**Speculation.** Work that runs although sequential code would have skipped it after an earlier
exit. psync speculates reads; a write runs early only where it is marked `#[psync::speculate]`.

**Strongly connected component (SCC).** A maximal set of functions that can all reach each other through calls. The driver solves each one as a fixed point.

**Summary.** Every effect a call to a function may have, through every function it calls.

**Thread effect.** The effect of a call that reaches a `thread_local!`, through any callee: on
another thread it sees another copy. In synchronous code it keeps the call on the calling thread
([Synchronous code](../phase2/using.md)).

**Token tree.** What a procedural macro receives: identifiers, punctuation, literals, and bracketed groups of further trees. See [Tokens](../foundations/tokens.md).

**Translation validation.** Checking each output of a transformer instead of proving the transformer. Certificates and `cargo psync check` validate each schedule psync produces. See [Certified schedules](../safety/certificates.md).

**Verb.** The first `_`-separated word of a method or function name (`delete` in `delete_pod`). Without a spec or facts, it decides what a call does. See [Names psync knows](../reference/names.md).

## What you can now decide yourself

- What a word means where the book uses it, with a link to where it is explained.
- Whether two chapters use one word the same way: each word is defined once, here.

## Where to start reading

- Jeanne Ferrante, Karl Ottenstein and Joe Warren, *The program dependence graph and its use in optimization*, ACM TOPLAS, 1987: dependence.
- Leslie Lamport, *How to make a multiprocessor computer that correctly executes multiprocess programs*, IEEE Transactions on Computers, 1979: what other observers may see.
- John Lucassen and David Gifford, *Polymorphic effect systems*, POPL 1988: effects.

Every term here is defined in the chapter that uses it first; [The literature, mapped](../literature.md) gives each a line of work.
