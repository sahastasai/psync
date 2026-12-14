# What we proved

psync's repository holds 519 theorems, written by hand in Lean 4, in the `verify/` directory. A
tool generates more, one for each certificate. This chapter names every hand-written theorem
and says, in plain words, what it states, what it means for psync, and why we believe it is the
right statement. It is a map: the [proofs chapter](../foundations/proofs.md) teaches you to read
Lean, and [Certified schedules](./certificates.md) shows the checker at work.

A script, `scripts/theorems.py --check`, lists the theorems of `verify/` and fails if this chapter
misses one or names one that no longer exists, so the map cannot fall behind the proofs.

## Definitions

- A **theorem** is a statement Lean has checked from the definitions, step by step. If the file
  builds, the statement holds, for every value of its variables.
- A **lemma** is a theorem proved as a step towards another. Here they are listed with the theorem
  they serve.
- A **counterexample** theorem proves that a statement is *false* for one concrete case. They show
  that a premise of a main theorem cannot be dropped.
- A **model** is the Lean definition a theorem talks about: a program as a list of operations on a
  state, a server as a function from a request and a state to a response and a new state. A theorem
  about the model says nothing about Rust until something ties the model to the code.
- A **premise** is an assumption of a theorem. Whether psync's code meets it is a separate
  question, answered by the macro, the compiler driver, a test or nobody. Each section says which.

## How we know they are right

1. **Lean checks every proof.** `lake build PsyncVerify GeneratedCerts` in `verify/` rebuilds them
   all, and CI runs it on every change. Lean's kernel is small and checks each step, whatever
   tactic produced it.
2. **Nothing is left open.** No file contains `sorry`, a proof left for later, or declares an
   `axiom` of its own. Where a file prints its axioms (`#print axioms`), the answer is a subset of
   Lean's three standard ones: `propext`, `Quot.sound` and `Classical.choice`. Most proofs need
   only the first two.
3. **The statements are tested against wrong programs.** A theorem can be true and still say less
   than you think, for example if a premise can never hold. So most files also prove that the
   checker *rejects* a broken certificate, or that the conclusion *fails* without a premise. Those
   are the counterexamples in the tables below.
4. **The model is tied to the code**, in four places: the macro writes each schedule's places into
   a certificate that Lean checks; `cargo psync check` reads the compiled code and confirms that it
   runs the plan the certificate describes; summaries of compiled MIR are checked against their
   bodies; and one real function, compiled and translated by Charon, is proved end to end. The rest
   of the gap, the premises nobody checks, is listed in
   [What is checked, what is assumed](../internals/soundness.md).

## The whole picture

Read from the bottom up, the theorems make one argument:

1. **Independent operations commute** (`Schedule.lean`). Two operations that touch different
   places can run in either order. From that, any interleaving of independent chains, and any
   schedule of levels of them, ends in the state of the program run in order.
2. **The same holds in the outside world** (`World.lean`), when "independent" means what a
   *commutativity specification* of the server says, and that specification is sound for the
   server. `Specs.lean` proves the specifications psync ships sound for HTTP, S3 and Kubernetes,
   and `Conflict.lean` proves psync's own conflict rule sound under stated facts.
3. **Exits are replayed correctly** (`Exits.lean`): recording each statement's outcome and
   replaying the first exit in program order gives the exit of sequential code, as long as only
   reads ran past it.
4. **Loops** (`Loops.lean`, `LoopRegion.lean`, `LoopLane.lean`, `LoopCert.lean`,
   `Streamed.lean`): prefetching a loop's prefixes, and splitting carried work off first, give
   the loop as written, with exits. So does running each rest as soon as its prefix finishes.
5. **A decidable checker is sound** (`Cert.lean`): if `check` accepts a certificate, and the
   certificate's independence is real, every run of the schedule equals the program.
6. **The independence is real for compiled code** (`Footprint.lean`, `CharonDrain.lean`): when the
   summaries of compiled functions pass a link check, the certificate's places cover the
   statements' real footprints, and the premise of step 5 is proved, not assumed.
7. **One theorem for a whole program** (`Family.lean`, `Lane.lean`): a program of certified
   regions, run by compiled code that follows the plans, ends where the program as written ends.
8. **What psync cannot promise** (`Shared.lean`, `Snapshot.lean`): other clients can see that
   calls overlapped, and a snapshot with a guarded commit repairs that.

`Tutorial.lean` stands apart: it is the proofs chapter's teaching file.

## Schedules in memory: `Schedule.lean`

The model: a program is a list of operations on a state, each with a footprint, the places it
reads and writes. Two operations are independent when neither writes what the other reads or
writes.

| Theorem | In plain words |
|---|---|
| `Independent.symm` | Independence is symmetric. |
| `commute` | Two independent operations give the same state in either order. The base of everything. |
| `runAll_append` | Running two lists one after the other is running their concatenation. |
| `commute_list` | An operation independent of every operation in a list can move from after the list to before it. |
| `interleave_correct` | Any interleaving of two chains, each kept in its order, with every pair across the chains independent, ends as running one chain and then the other. This is what a join does. |
| `interleaveAll_mem` | Every operation of an interleaving of many chains comes from one of the chains. |
| `level_correct` | The same for any number of pairwise independent chains: one level of psync's schedule. |
| `levels_correct` | A schedule of levels, each in any interleaving, ends as all the chains run in order. |
| `speculation_harmless` | Operations that write nothing leave the state unchanged: the reads psync may run past an exit change nothing. |
| `reorders_correct` | An order that only moves operations earlier past independent ones has the effect of the program as written. |
| `replay_correct` | Running every operation, recording each outcome, and replaying the first exit in program order gives the state and exit of sequential code, provided only reads run past the first exit. |
| `recording_slot` | A statement that records its outcome in its own slot is an ordinary operation, and the slot holds that outcome. So all the theorems above cover programs with exits. |
| `narrow_covers` | Per-argument narrowing keeps the real writes: when a callee writes only within both the token rule's set $W$ and its `writes_args` set $F$, the narrowed set $W \cap F$ holds every real write and is a subset of $W$. |
| `narrow_keeps_conflicts` | **Narrowing loses no conflict.** If declared footprints cover the real ones and each call's real writes lie in its `writes_args` set, independence of the narrowed footprints implies real independence. The premise is what `psync-check` must establish from MIR; the theorem does not check the MIR pass itself. |

**What it means for psync:** the schedule psync builds, chains joined level by level, computes
what the function computes, if the edges are right. **Premise:** the footprints are complete,
and psync draws an edge between every pair that is not independent. The access and effect
analyses are responsible for both; sections 5 and 6 below close most of that gap.

### Statements on threads: `MicroSteps.lean`

The theorems above interleave whole statements. Threads interleave finer: one chain's statement
runs while another chain is in the middle of one. Here each statement is *refined* by the
micro-steps the machine runs for it: in order they run as the statement does, and each stays
inside the statement's footprint (it writes only what the statement writes, and reads only what
the statement reads or writes, so a statement may read back a temporary it just wrote).

| Theorem | In plain words |
|---|---|
| `refines_independent` | The micro-steps of two independent statements are independent of each other. |
| `runAll_microChain` | A chain's micro-steps, in order, run as its statements do. |
| `mem_microChain` | Every micro-step of a chain belongs to one of its statements. |
| `pairwise_micro` | Pairwise independent chains stay pairwise independent at the grain of micro-steps. |
| `runAll_microChains` | The chains' micro-steps, chain after chain, run as the chains' statements do. |
| `micro_level_correct` | Any interleaving of all the chains' micro-steps, each chain's own in order, ends in the state of running the chains' statements one after another. |
| `micro_needs_footprint` | The premise is needed. A statement that uses location 0 as a temporary and puts it back never changes it, so a footprint without it looks independent of a statement that reads location 0. On threads, that read can see the temporary, and the level ends differently. |

**What it means for psync:** a level of [synchronous code on threads](../phase2/using.md) ends as
the level does when its statements run whole and in order. **Premise:** a statement's footprint
covers everything it touches, temporaries included, and the threads' execution is some
interleaving of micro-steps. Safe Rust's guarantee for data-race-free programs gives the second;
it is not modelled.

## The outside world: `World.lean`

The model adds a server: a world is the client's memory, the server's state and a log of
responses. A **commutativity specification** says which pairs of requests commute; it is
**sound** for a server when every pair it allows really leaves the same server state and the same
responses in either order.

| Theorem | In plain words |
|---|---|
| `Sys.runAll_append`, `Sys.commute_list`, `Sys.interleave_correct`, `Sys.level_correct`, `Sys.levels_correct`, `Sys.reorders_correct` | The theorems of `Schedule.lean`, again, for any system with an independence relation, so that they apply to the world. |
| `interleave_mem`, `interleaveAll_mem` | Every step of an interleaving comes from one of the chains. |
| `req_stable` | A statement sends the same request when another statement's update does not touch what it reads. |
| `upd_comm` | The client-side updates of two independent statements commute. |
| `record_comm` | Recording two responses in different log entries commutes. |
| `world_commute` | Independent statements commute in the whole world: the same client state, server state and response for every call. |
| `world_levels_correct` | **The theorem.** If the specification is sound for the server, every interleaving of every level of psync's schedule ends as the sequential program does, responses included. |
| `empty_spec_sound` | The empty specification, psync's default for an unknown service, is sound for every server. Every two calls to that service stay ordered. |
| `kvSpec_sound` | A specification for a key-value server that counts every request, as a rate limiter does, is sound. |
| `get_count_not_commute` | Counterexample: a `get` and a `count` on that server do not commute. |
| `psync_rule_unsound_for_counters` | Counterexample: psync's built-in rule, which lets two reads overlap, is *not* sound for a server whose reads change its state. |
| `psync_rule_sound_for_gets` | It is sound for two plain `get`s. |

**What it means:** psync's guarantee about the network is relative to a specification of the
service. With no specification it keeps every call to a service in order, which is always
correct. **Premise:** the specification psync uses is sound for the real server. That is
proved for the shipped specifications in the next section, and assumed for names and
declarations ([What psync guarantees about the outside world](./world.md)).

## Specifications and the conflict rule: `Specs.lean`, `Conflict.lean`

| Theorem | In plain words |
|---|---|
| `lpre_self`, `apart_ne`, `apart_symm` | Paths: a path is a prefix of itself; two *apart* paths (neither a prefix of the other) differ, in either order. |
| `upd_comm`, `upd_ne`, `upd_upd` | Updating two different keys commutes; an update leaves other keys alone; the later of two updates to one key wins. |
| `below_upd` | Updating a key outside a subtree leaves the subtree unchanged. |
| `inNs_upd` | Updating an object in one Kubernetes namespace leaves the other namespaces unchanged. |
| `httpSpec_sound` | The HTTP specification (methods on paths) is sound, whatever `POST` does. |
| `http_put_twice_not_commute` | Counterexample: two identical `PUT`s are idempotent but do *not* commute, since the first answers `201` and the second `200`. |
| `s3Spec_sound` | The S3 specification is sound, including identical `PUT`s and `DELETE`s. |
| `s3_puts_differ_not_commute` | Counterexample: two `PUT`s of different bodies to one key do not commute. |
| `kube_reads_sound` | Two Kubernetes reads commute. |
| `kube_writes_not_commute` | Counterexample: writes to *different* Kubernetes objects do not commute, because the first gets the lower `resourceVersion`. |
| `kube_simulation` | Erasing `resourceVersion`s commutes with every request. |
| `kubeSpec_sound` | So the Kubernetes specification is sound for the server with versions erased. |
| `kube_commutes_up_to_rv` | Requests it allows commute, objects and responses alike, up to `resourceVersion`s. |
| `reads_commute` | In `Conflict.lean`'s model of psync's effects: two reads commute. |
| `conflict_sound` | **psync's conflict rule is sound**: if it finds no conflict between two effects, they commute, given four facts about the server: a read changes nothing, calls on different domains commute, calls on different keys of one domain commute unless both are ordered, and calls declared commuting do. |
| `unclassified_write_breaks_it` | Counterexample: a call that is taken as a read but writes breaks the rule. This is why an unclassified call is an ordered write ([Side effects](./effects.md#unclassified-calls)). |

**What it means:** the rules psync applies to services are not guesses. Each shipped
specification is proved sound against a model of the service, and the counterexamples show
exactly what a weaker rule would get wrong, such as Kubernetes versions. **Premise:** the model of
each service, and the four facts, match the real service. That comes from the service's documentation, not from a proof.

## Early exits: `Exits.lean`

| Theorem | In plain words |
|---|---|
| `runAll_frame` | Operations that write nothing at a place leave it alone. |
| `op_agree`, `recProg_agree` | Recording outcomes in slots changes nothing off the slots: the recording program agrees with the plain one there. |
| `exits_restrict` | **Exits under reordering.** Any run that ends as the recording program does has the state of sequential code with exits, off the slots, and replaying its slots in program order gives the sequential exit. |
| `exits_reorders` | The same, for any reordering past independent statements. |
| `exits_levels` | The same, for psync's schedules of levels. |
| `specSafe_of_noexit`, `seqX_noexit` | With no exit, nothing is waived, and sequential code with exits is plain sequential code. |
| `exits_free` | Without exits, a reordering's state is exactly the sequential state. |
| `exits_need_specsafe` | Counterexample: if a statement after the first exit writes, the result differs. |
| `firstExit_append`, `outcomes_append`, `specSafe_after` | Once an exit is recorded, later outcomes are never replayed, and no statement after it writes. |
| `interleave_readonly` | Operations that write nothing, interleaved anywhere in a run, leave its state as it was. |
| `cut_correct` | **Dropping work past an exit is sound.** If an exit fires among the first statements, running those, with any part of the later ones in any order, and replaying the first statements' outcomes, gives sequential code's state and exit. |
| `cut_needs_exit_first` | Counterexample: dropping a statement before the exit, which might exit first, replays the wrong exit. |
| `seqX_of_firstExit_none` | If no recorded outcome exits, sequential code with exits is the plain run; no `SpecSafe` premise is needed, since nothing ran past an exit. |
| `exits_commit` | **Committing a silent replay.** If a run ends as the recording program does and its slots record no exit, its state off the slots is the plain sequential state. |
| `exits_commit_needs_none`, `exits_commit_needs_none_slots` | Counterexamples for `exits_commit`: drop the premise that the replay is silent, and committing the run gives the wrong state, both for the whole state and with every other premise holding at the slot level. |

**What it means:** `?`, `return`, `break` and `continue` inside concurrent chains behave as in the
code as written. The first exit in program order wins, and the state is right everywhere except
the outcome slots, which the generated code drops. Once a chain has exited, the join may also drop
the later chains that only read, unfinished ([A lost bet is
dropped](../guide/exits.md#a-lost-bet-is-dropped)): `cut_correct`. **Premise:** nothing after a possible exit
writes before the exit is decided. That is the rule *exit before a write* in
[Edges](../internals/access.md#edges), and the driver's `speculative-write` check.

## Loops: `Loops.lean`, `LoopRegion.lean`, `LoopLane.lean`, `LoopCert.lean`, `Streamed.lean`, `StreamLane.lean`, `StreamRegion.lean`, `ParRests.lean`

A prefetched loop splits each item into a *prefix* run ahead for every item, and a *rest* run in
order; fission also splits off a *carried* part that later items need.

| Theorem | In plain words |
|---|---|
| `mem_upTo`, `mem_chains`, `flatten_chains`, `pairwise_snoc` (`Loops.lean`) | Bookkeeping: which items a level holds, and that adding a chain independent of the earlier ones keeps a level pairwise independent. |
| `prefetch_two` | Two items: running both prefixes first equals the loop, if item 0's rest is independent of item 1's prefix. |
| `prefetch_seq` | The same for `n` items. |
| `prefetch_correct` | And for every interleaving of the prefixes: **prefetching is correct** when the prefixes are pairwise independent and no rest touches a later prefix. |
| `prefetch_needs_independence` | Counterexample: without the second condition the result differs. |
| `ahead_snoc`, `ahead_zero`, `mem_ahead`, `seqX_append_none`, `seqX_append_some`, `seqX_none_run`, `seqLoopX_ops`, `prefetch_exits_aux` | Steps of the proof with exits, by induction over the items. |
| `prefetch_exits` | **With exits:** the prefetched loop, which replays the recorded outcomes in item order, has the sequential loop's exit, and its state off the prefixes' dead outputs. |
| `prefetch_needs_dead` | Counterexample: a later prefix that writes live state changes the result of a loop that exits early. |
| `fission_seq`, `fission_correct` | **Fission:** carried parts in order, then the prefixes in any interleaving, then the rests in order, is the loop as written, under the independence conditions. |
| `fission_needs_independence` | Counterexample: a carried part that an *earlier* item's rest reads breaks fission. |
| `prefetch_needs_distinct` | Counterexample: two items with the same key break prefetching. This is why items must name different objects. |
| `indep_map_above`, `streamed_inv` (`Streamed.lean`) | Steps of the proof for streamed rests: what a schedule so far has run equals the first items as written, then the finished prefixes still waiting. |
| `streamed_correct` | **Streamed rests:** prefixes finishing in any order, and each rest running as soon as its own prefix has finished, after the rests before it, ends as the loop as written. The conditions are those of `prefetch_correct`. This is the order a loop marked [`#[psync::stream]`](../guide/loops.md#streamed-rests-psyncstream) runs, so that its CPU work overlaps its I/O. |
| `prefixes_first_streamed` | Today's order, every prefix then every rest, is one such schedule. |
| `streamed_needs_own_prefix` | Counterexample: a rest run before its own prefix gives a different result. |
| `fresh_fill`, `fill_self` (`StreamLane.lean`) | Streamed rests in the family: a prefix that finishes buffers what it computes from the state at that moment, and an item's turn always finds its own prefix finished. |
| `stream_correct` | **Streamed rests as a member of the family:** for every loop psync accepts and every schedule of which prefixes finish before each item's turn, the streamed loop runs as the loop as written, carrying the same buffer. The invariant is that every buffered value of a later item still equals what its prefix would compute now. |
| `streamSpec_state`, `stream_state_correct` | The buffer never reaches the program's state: from an empty buffer, the streamed loop's state after any number of items is the state of the loop as written. |
| `stream_needs_indep` | Counterexample: when a rest writes what a later prefix reads, and that prefix finishes early, the streamed loop ends differently. |
| `pend_congr`, `pend_split`, `mem_pend`, `pend_zero`, `cat_nil` (`StreamRegion.lean`) | Bookkeeping for the prefix steps run so far, item by item. |
| `sexec_inv`, `sexec_correct` | A streamed execution step by step: prefix steps of later items in any interleaving, each rest as one block once its own prefix has finished. Every complete one runs as every prefix, then every rest. |
| `LoopRegion.agree_streamed` | **A loop certificate covers streamed rests:** from the same certificate check and footprint premise as `LoopRegion.agree`, every streamed execution after the carried level ends as the loop as written. So `psync-cert` certifies a loop marked `#[psync::stream]` with the same check. |
| `sexec_one` | Example: one item's prefix step, then its rest, is a streamed execution. |
| `mem_segR`, `sexec_rests` (`ParRests.lean`) | Rests on threads: the ready rests of a batch, one after another, are a streamed execution. |
| `pexec_sexec` | When the rests of different items are independent (`rr`), a batch of ready rests run interleaved, as threads run them, ends where the same rests one by one do. |
| `ParLoopRegion.agree_par` | **Rests on threads, correct:** with the loop check, `rr`, and the footprint premise for rests, every execution whose ready rests run interleaved ends as the loop as written. This is the order of a loop marked [`#[psync::stream]` and `#[psync::par]`](../guide/loops.md#rests-on-threads-psyncpar-on-a-streamed-loop). |
| `par_needs_rr` | Counterexample: two rests where one reads what the other writes, run as a batch, can end differently. |
| `mem_cat`, `mem_chs`, `flatten_chs`, `pairwise_one`, `pairwise_snoc` (`LoopRegion.lean`) | Bookkeeping for the loop's levels. |
| `swap` | Two blocks whose steps are pairwise independent swap. |
| `loop_seq` | Carried parts, prefixes, rests, in that order, is the loop as written. |
| `LoopRegion.agree` | The loop as scheduled agrees with the loop as written, for any execution the world chooses. |
| `fanOut_ok`, `takeThenWrite_ok`, `deduplicated_ok` | The loop checker accepts three loops from the tests. |
| `fanOutReadsOut_rejected`, `fanOutWrites_rejected`, `fanOutShared_rejected`, `takeThenWriteBorrowed_rejected`, `deduplicated_needs_hint` | It rejects five mutants of them: a prefix that reads an output, a prefix that writes the world before an exit, a target that does not depend on the item, a write to borrowed state past an exit, and a shared cache without `#[psync::independent]`. |
| `LoopCert.hiding_nil` | Hiding no observed place leaves a loop certificate unchanged. |
| `countedFanOut_hidden_ok`, `countedFanOut_strict` | A loop with a counter is safe once the counter is marked observed, and unsafe with it counted. |
| `loop_prefetch_correct` | **The family theorem for loops:** from any state where the prefix level has run, the prefetched loop's run equals the loop's, for every accepted loop. |
| `lane_needs_indep` | Counterexample: without independence it fails. |
| `op_prefetch_correct`, `op_idem`, `prefetched_init` | The same over the loop's own operations, and the prefix level establishes the starting condition, in any interleaving. |

**What it means:** psync's loop rewrite is correct for every item count and every interleaving,
with exits, as long as the checker's conditions hold. The counterexamples are the reasons for
psync's rules about loops ([Loop rewriting](../internals/loops.md)). **Premise:** items name
different objects, checked at run time for files and assumed for services (assumption 4 in
[What is checked, what is assumed](../internals/soundness.md)).

### A prefetch as a speculation: `LoopGuard.lean`

The loop rewrite uses item `i+1`'s prefetched value whether or not it is still current, so it is
correct only under the macro's rule `indep` (`lane_needs_indep` is the mutant). Here the prefetch
is a **speculation** instead. At use, a guard recomputes the prefix on the current state and
compares. If they agree, the prefetched value is used. If not, it is discarded and the recomputed
value is used. The disagreement is the guard's *exit* in the sense of `Exits.lean`: an outcome
checked at use, not assumed.

| Theorem | In plain words |
|---|---|
| `guard_eq_spec`, `guarded_prefetch_correct` | **The guard alone makes speculation safe:** the guarded step is the loop's own step for every loop and every buffer, so the guarded run equals the loop as written from any start. No `indep` is assumed. |
| `guard_agrees`, `guard_silent_step`, `spec_inv` | Under `LoopLane`'s invariant the guard never disagrees, so the guarded step is psync's unguarded step: the guard costs a comparison, never a re-read. Along the loop as written, `indep` keeps that invariant. |
| `guard_fires_on_mutant`, `mutant_fires` | **Not vacuous:** on `lane_needs_indep`'s mutant the guard fires at item 1. The guarded run still equals the loop as written, while the unguarded run does not. |
| `guard_silent_model` | **Replay with a recorded exit:** run the unguarded rewrite and record at each item whether the guard would fire. If none fires, the unguarded run equals the loop as written. |
| `indep_silent`, `indep_via_guard` | **The static rule implies the dynamic check:** on every loop the macro accepts, started from a prefetched buffer, the recorded guard never fires. The guard accepts every loop the macro accepts, and more. |
| `fresh_dep`, `guardX_exit_none`, `guardList_silent`, `guardList_fresh`, `guardList_eq_map`, `firstExit_outcomes_none` | Lemmas: whether a prefetched value is fresh depends only on its reads and writes, and a list of guarded items records no exit when each is fresh. |
| `guardX_silent_correct`, `fresh_silent` | **The guard as an `Exits.lean` exit:** run the rests one after another as statements with exits. If no exit fires, the state is the loop as written. From a prefetched state under the macro's rule, no exit fires. |
| `guard_exits_commit` | The same under reordering: the guarded items, each recording its exit in its own slot, may run in any order `Exits.lean` allows. If no slot records an exit, the state off the slots is the loop as written. |
| `run_opModel`, `guard_prefetch_end_to_end` | **Prefetch, then guard, end to end:** the prefixes complete in any order, the guarded rests then record no exit, and the state equals the loop as written. |
| `wCfg_end_to_end`, `wCfg_two_example`, `wCfg_exits_commit` | The end-to-end hypotheses hold on a concrete family `wCfg n` for every `n`. For `n = 2` with prefixes completed out of order, inputs 5 and 7 reach the accumulator and no exit fires. |
| `input_write_fires`, `unrelated_write_silent` | A write to item 1's input after its prefetch makes the saved value stale, and the exit fires. An unrelated write leaves it silent. |

**What it means:** a prefetch need not be proved independent ahead of time if its use checks it.
The check must hold on every item, and a fired check falls back to the read. **Premise:** a real
guard must recompute the prefix, which costs the read the prefetch hid. It pays only when the
comparison is cheaper, such as a version number (`LoopVersion.lean`). That the emitted Rust runs
this guard is P5, not proved.

### Buffering a speculation's writes: `LoopBuffer.lean`

`LoopGuard.lean` lets a speculated item read stale state and checks it at use. Here the item's
writes are also kept off the state: each speculated item writes into a **buffer**, and the buffer
is committed only when the item's guard agrees. A window of such buffers is a pipeline.

| Theorem | In plain words |
|---|---|
| `bufStep_eq`, `bstep_eq`, `view_bufRun`, `buffered_eq_recover`, `buffered_correct` | **Buffered speculation is correct from any state:** the buffered step is the loop's iteration at every state, and it equals the discard-and-recover run. |
| `bufLane_correct` | The family theorem: the buffered step is a psync Lane whose run equals the loop as written. |
| `bufRun_support`, `bufChain_support` | A location is buffered exactly when the item writes it, so a buffer of size $\lvert W\rvert$ suffices; a chain buffers the union of the write sets. |
| `view_bufChain` | Committing a chain of buffers once is running the items in order. |
| `through_breaks`, `throughLane_breaks`, `underbuffer_breaks`, `stale_chain_breaks` | **Mutants:** writing through instead of buffering gives 8 where the loop gives 5, and `step_ok` fails even with `Inv = True`; dropping a write-only location loses the write; reading the stale base of a chain gives 0, not 7. |
| `pipe_eq_recover`, `pipe_correct`, `pipe_needs_bound`, `keep_layers_breaks`, `recover_add` | **Pipelined discard** is correct under a bound and the bound is needed; keeping a later item's layer after an earlier one is discarded is wrong (the loop gives 6, the kept layer does not). Recovery splits at any point. |
| `pipeW_eq_recover`, `pipeW_correct`, `pipeW_needs_bound`, `stale_window_breaks` | The same for a bounded window of every size. |
| `length_specLayers`, `specLayers_snoc`, `slide_eq_recover`, `slide_correct`, `slide_needs_bound`, `slide_stale_breaks` | **A sliding window** is correct for every window size, with invariant "the window is the speculated layers of the next `min (w+1) m` items over the committed state"; refilling the window from a stale state breaks it. |

**What it means:** buffering turns a speculation into a transaction, so a failed guard needs no
undo. **Premise:** the buffer must hold the whole write set; the emitted Rust doing so is P5.

### A bound on items in flight: `LoopBound.lean`

| Theorem | In plain words |
|---|---|
| `bstep_step`, `bsteps_steps`, `bstep_bound`, `bsteps_bound` | Every bounded step is an unbounded step, and no step exceeds the bound on items in flight. |
| `bounded_final`, `bsteps_seq` | A finished bounded run yields the outputs in input order; with bound $b \ge 1$, admitting then completing one item at a time reaches the first $k$ outputs. |
| `bounded_run_exists` | **Not vacuous:** for $b \ge 1$ every input list has a finished bounded run. |
| `bstep0_active`, `bound_zero_stuck`, `bound_zero_no_finish` | **Mutant:** with bound 0 nothing is admitted, so no run on a nonempty list finishes. |

### A write counter as the stamp: `LoopCounter.lean`

| Theorem | In plain words |
|---|---|
| `prefetch_inv`, `cstep_inv` | A buffer prefetched at the start state satisfies the invariant "every stamp is at most the counter, and a stamp equal to the counter holds the prefix's current value"; one counter-guarded step keeps it and matches the loop as written. |
| `counter_prefetch_correct` | If every step reported clean writes nothing (`Clean`), the counter-guarded run's state equals the loop as written. No read-set analysis is needed. |
| `never_bump_breaks`, `always_bump_ok` | **Mutant:** a counter that is never bumped keeps a stale prefetch and gives the wrong answer; bumping on every step gives the spec's answer. |
| `exactDirty_clean`, `exactDirty_least`, `exact_prefetch_correct` | The exact flag "this step changed the state" is clean, and it is the least clean flag; with it the theorem holds with no premise left. |
| `reread_mono`, `cstep_counter_mono`, `run_buf`, `run_counter_mono`, `rereads_mono`, `exactDirty_rereads_least` | A clean flag that bumps less keeps the counter lower and never causes more re-reads; the exact flag re-reads least. |

### Slot indices of `join_all_bounded`: `LoopSlots.lean`

| Theorem | In plain words |
|---|---|
| `inv_init`, `inv_step`, `inv_steps`, `lt_of_getElem?_eq_some`, `get_push` | The bookkeeping invariant (each active future owns a distinct empty slot; filled slots hold their item's output) holds at the start and after any admission or completion. |
| `final_eq_map`, `run_final`, `filterMap_some_map` | **Final vector in input order:** when everything is admitted and nothing is in flight, the slots read in order are the outputs in input order, whatever order the futures completed in. |
| `mapM_map_id`, `final_mapM` | **Earliest error:** replaying the final slots in order gives the same first error as running the loop sequentially. |

**Scope:** a model written by hand from `src/graph_rt.rs`; the link to the Rust (P5) stays open.

### Completion order meets the loop proof: `LoopBridge.lean`

| Theorem | In plain words |
|---|---|
| `TSteps.steps` | Forgetting the completion trace gives a run of the slot model. |
| `trace_perm_inv`, `trace_perm_range` | Completed and active indices together are a permutation of the admitted indices; when all inputs are admitted and nothing is active, the completion trace contains every input index exactly once. |
| `upTo_eq_map_range` | The list of the first $n$ operations is the map over indices $0, …, n-1$. |
| `join_prefetch_correct` | Under pairwise prefix independence and independence of each earlier rest from each later prefix, prefixes in completion order followed by rests in input order give the sequential loop's state; the result slots contain the input-order outputs. |
| `tsteps_seq`, `join_run_exists` | Admitting and completing one item at a time constructs a run through any input prefix, and hence a finished run. |
| `runAll_skip_copy_zero` | Any list of skips and copies from location 0 to location 2 preserves the all-zero state. |
| `join_needs_independence` | **Mutant:** prefix independence alone is insufficient. With two inputs, an earlier rest writes what the later prefix reads; every finished completion order gives 0 where the sequential loop gives 1. |

**Premise:** this is the hand-written slot model, with pure item outputs. The connection to
Rust's runtime remains P5; the existence theorem supplies a finished witness, not a fairness
or termination guarantee for every scheduler.

### Panics replay in input order: `LoopPanic.lean`

| Theorem | In plain words |
|---|---|
| `pstep_poll` | Forgetting the stop flag turns a panic-model step into a poll-model step. |
| `stopped_step`, `psteps_sim` | The stop flag keeps a witness: an admitted input that panics. From the initial state, a run retains this witness and simulates a poll-model run. |
| `prefix_eq_map` | With no active items, the result slots are the outputs of the admitted input prefix. |
| `mapM_take_of_error` | A prefix containing a failing input has the same sequential result as the whole input list. |
| `poll_panic_final` | Once admission has stopped on panic or exhausted the inputs, and nothing remains active, replaying slots in input order equals the sequential loop, including its first panic. |

**Premise:** each item's outcome is a pure, total function of its input. Tokens, wakers,
and the mechanical connection to Rust are outside this hand model.

### Why purity matters: `LoopImpure.lean`

| Theorem | In plain words |
|---|---|
| `run_in_order`, `run_reversed` | When an item adds the shared completion count to its input, two legal completion orders produce `[10, 21]` and `[11, 20]`. |
| `no_pure_f` | No single pure function of the input describes both finished result vectors. This is a counterexample to dropping purity, not a claim that every impure body depends on order. |

### Making mutant verdicts explicit: `LoopMutant.lean`

| Theorem | In plain words |
|---|---|
| `pins_ne` | If two results equal distinct witness values, the results differ. |
| `pins_ne'` | The same conclusion retains an additional premise, such as a guard firing. |

### Version stamps instead of footprints: `LoopVersion.lean`

| Theorem | In plain words |
|---|---|
| `honest_of_prefetch` | If the stamp covers what each item reads, a buffer filled by prefetching is honest: a matching stamp means the prefetched value is the one the item would read now. |
| `stamp_eq_spec` | With an honest buffer, one stamp-checked step equals one step of the plain loop. |
| `stamp_prefetch_correct` | Every run of the stamp-checked loop equals the plain loop, as a psync Lane. |
| `blind_stamp_breaks` | Mutant: a stamp that the writes do not change keeps a stale prefetch, and the result differs. |
| `covering_stamp_ok` | The same example with a covering stamp sees item 0's write at item 1. |

### Replaying the runtime's results: `LoopReplay.lean`

| Theorem | In plain words |
|---|---|
| `upTo_unwritten` | A location no earlier item writes still holds its snapshot value. |
| `replay_eq` | For pairwise independent items, writing each snapshot result back in index order equals running the items in order. |
| `upTo_fresh` | Running an item that has already run again changes nothing, when it reads nothing it writes. |
| `poll_init` | The state after replaying the slots `poll` leaves satisfies the loop Lane's `Init`. |
| `replay_needs_indep` | Mutant: without independence, no replay of snapshot results matches the in-order run. |

### Any completion order: `LoopPerm.lean`

| Theorem | In plain words |
|---|---|
| `interleave_single` | Inserting one operation anywhere in a list is an interleaving of that operation with the list. |
| `interleaveAll_of_perm` | Every permutation of a list interleaves the list's single-operation chains. |
| `chains_eq_map` | The single-prefix chains are the prefixes `p 0, …, p (n-1)` split into singletons. |
| `prefetch_correct_perm` | If the prefixes complete in any order and the rests then run in item order, the state is the sequential loop's state, under the same independence hypotheses. |
| `witness_indep` | Both independence hypotheses hold for a small witness loop, for every `n`. |
| `witness_nontrivial` | The witness is not trivial: its rest reads what its prefix wrote, and the prefix changes the state. |
| `witness_prefetch_correct` | `prefetch_correct_perm` applied to the witness loop. |

### The runtime's poll loop: `LoopPoll.lean`

| Theorem | In plain words |
|---|---|
| `steps_trans` | Two runs of slot steps compose into one run. |
| `steps_head` | One slot step followed by a run is a run. |
| `pass_steps` | One `retain_mut` pass that completes the ready futures is a run of `complete` steps. |
| `pass_length` | A pass keeps the number of result slots. |
| `pollStep_sim` | Each `poll` step keeps the ghost counter equal to the number of filled slots, and is a run of model steps. |
| `pollSteps_sim` | The same holds for any run of `poll` steps. |
| `poll_final` | From the start, once the input is exhausted and nothing is in flight, `poll`'s slots are `xs.map f` in input order. |

### Recovery after a fired exit: `LoopRecover.lean`

| Theorem | In plain words |
|---|---|
| `recover_step` | One recovering step: if the exit is silent, run the guarded rest; otherwise discard the speculative output and re-run the item as written. |
| `recover_run` | For items `a, …, a+m-1` within the bound, the recovering run from the loop's state at `a` reaches the loop's state at `a+m`. |
| `recover_correct` | From any state, with no freshness or independence premise, the recovering run equals the loop as written. |
| `recover_silent` | When no exit fires, the recovering run is the guarded `seqX` run. |
| `keep_breaks` | Mutant: keeping the speculative output after a fired exit leaves the accumulator at 0, while recovery and the loop give 5. |
| `recover_needs_bound` | Mutant: past `c.n` the recovering run and the loop differ, so `k ≤ c.n` is needed. |

### A stamped window: `LoopStampWindow.lean`

| Theorem | In plain words |
|---|---|
| `stampCommit_eq` | One commit step is the loop's step: a stale window recovers, a fresh one commits its checked head. |
| `stampWindow_init` | A newly built window is fresh at any starting epoch. |
| `stampWindow_bump` | An epoch bump makes every layer of an older window stale, whatever it holds. |
| `stampCommit_stale_breaks` | Mutant: accepting a stamp that missed a bump commits 1 instead of 5. |
| `stampSlide_eq_recover` | The stamped sliding window equals the recovering run, from any window satisfying `SInv`. |
| `stampSlide_correct` | The stamped sliding window equals the loop, from any `SInv` window, fresh or stale. |
| `slide_ignores_stamp_breaks` | Mutant: a window that ignores stamps commits 1 on a bumped window, while the stamped window and the loop give 5. |

### Foreign writes and epoch bumps: `LoopStampBump.lean`

| Theorem | In plain words |
|---|---|
| `AllBump.cleanW` | If every foreign write bumps the epoch, the schedule satisfies `CleanW`. |
| `interfere_SInv` | A bumped write only makes the window stale, and an unbumped one leaves the state unchanged; either way `SInv` holds. |
| `stampSlideEnv_eq_recoverEnv` | Under `CleanW`, the stamped window equals the loop under the same foreign writes. |
| `recoverEnv_none` | With no foreign writes, the loop under interference is the loop as written. |
| `stampSlideEnv_missed_bump_breaks` | Mutant: a write that moves the accumulator without a bump makes the window commit 1, while the loop gives 5. |
| `cleanW_not_clean` | `CleanW` is strictly weaker than `AllBump`: an unbumped no-op write satisfies only the first. |
| `cleanW_state_flag` | A bump flag read from the state is needed: clearing a location that bumps only when it changes something satisfies `CleanW`; never bumping does not, and neither does `AllBump`. |

### Foreign writes from counter-guarded loops: `LoopStampCounter.lean`

| Theorem | In plain words |
|---|---|
| `Clean.cleanW` | LoopCounter's `Clean` at every write site gives `CleanW` for any schedule of those sites. |
| `interfere_counterEnv` | Under `CInv`, a slot's epoch and state are the counter-guarded loop's `cstep` at its site. |
| `stampSlide_counter_eq` | Given `Clean`, the stamped window equals the loop under foreign LoopCounter writes. |
| `counterEnv_no_bump_breaks` | Mutant: LoopVersion's write site scheduled with no bump is neither `Clean` nor `CleanW`. |

### The adjacent premise is too weak for all-at-entry prefetch: `LoopAdjacent.lean`

| Theorem | In plain words |
|---|---|
| `af_dep`, `ag_frame` | Facts about the three-item example: item 2's prefix reads what item 0 writes, and item 1 touches neither. |
| `adjacent_not_enough` | **The adjacent premise is not enough.** Every item's writes miss the next item's reads, and every loop field holds except `indep`, yet psync's all-at-entry prefetch and the loop as written differ. So the all-at-entry schedule needs `∀ i < j`, not only adjacent items. |

### The depth-one pipeline: `LoopPipe.lean`

| Theorem | In plain words |
|---|---|
| `upd_self`, `pipeSpec_fst` | Bookkeeping: the ghost buffer never reaches the state, so the spec's state is the plain loop's from any buffer. |
| `pipe_correct` | **Depth one is correct.** If the buffer starts with the first item's read, and no item writes what the next item reads, the pipeline that issues `read (i+1)` before `body i` ends in the loop's state. |
| `pipe_adjacent_ok` | On `adjacent_not_enough`'s input, where the all-at-entry run differs from the loop, the depth-one pipeline agrees with it. |
| `pipe_needs_adj` | Mutant: item 0's rest writes the total that item 1's prefix reads, so the adjacent premise fails and the pipeline differs from the loop. |

### Reads issued only inside the loop: `LoopPipeIssue.lean`

| Theorem | In plain words |
|---|---|
| `issue_step_agree`, `issue_run_agree` | The pipeline that issues `read (i+1)` only when `i + 1 < n` keeps the same state as `LoopPipe`'s, and the same buffer below `n`. |
| `issue_correct` | So it ends in the loop's state, with no premise about a read past the loop. |

### A depth-d window: `LoopPipeDepth.lean`

| Theorem | In plain words |
|---|---|
| `depth_one`, `slot_frame`, `depthSpec_fst` | Bookkeeping: depth one is `LoopPipe`'s step; a slot in the window keeps its value across a body that the window premise keeps away from it; the ghost buffer never reaches the state. |
| `depth_correct` | **Depth d is correct.** If the prologue reads the first `d` items, and no body writes what a read in its window (`i < j ≤ i + d`) depends on, the pipeline ends in the loop's state. Depth one is the adjacent premise; depth `n` is psync's `Cfg.indep`. |
| `depth_needs_win` | Mutant: `LoopAdjacent`'s items at depth two satisfy the adjacent premise but not the window premise, and the pipeline differs from the loop. |

### A guard at depth one: `LoopPipeGuard.lean`

| Theorem | In plain words |
|---|---|
| `gSpec_fst`, `ofPCfg_step`, `uStep_silent`, `silentU_silent` | Bookkeeping: the ghost buffer never reaches the state; a `LoopPipe` configuration gives a guarded one; a silent guard leaves the unguarded step unchanged. |
| `gpipe_correct` | **Guarded depth one.** From the read issued before the loop, the pipeline that re-reads when its guard reports a clash ends in the loop's state, with no read or write sets. |
| `gpipe_mutant_ok`, `gpipe_mutant_fires` | On `pipe_needs_adj`'s mutant the guarded pipeline agrees with the loop, and the guard is needed: after item 0's body the prefetch for item 1 is stale. |
| `upipe_silent_correct` | If the guard never fires, the unguarded run equals the loop. |
| `upipe_checked_correct` | **Self-checked speculation.** If the guard, evaluated on the unguarded run itself, never fires, that run equals the loop. |
| `mutant_not_silent`, `mutant_not_silentU` | On `LoopLane`'s mutant the guard must fire at item 0, and the self-check fails there too. |

### The guard is an exit: `LoopPipeExit.lean`

| Theorem | In plain words |
|---|---|
| `pipeX_runAll`, `firstExit_append_none`, `pipeX_silentU` | Each iteration is an `XOp` whose exit is the guard; a replay whose exits are silent is the self-check `SilentU`. |
| `pipe_exits_commit` | **The guard as exit.** If the replayed exits of the first `k` iterations are silent, `Exits.lean`'s rule commits the speculation: sequential execution with exits is the loop. |
| `mutant_exits` | On `LoopLane`'s mutant the replay records the exit at item 0. |

### The depth-d guard is an exit: `LoopPipeDepthExit.lean`

| Theorem | In plain words |
|---|---|
| `gdSpec_fst`, `ofDCfg_step`, `dU_silent`, `dSilentU_silent`, `dpipeX_runAll`, `dpipeX_silentU` | Bookkeeping, as at depth one: a silent replay of the iterations' exits is `dSilentU`. |
| `gd_correct` | **Guarded depth d.** From a prologue that reads the first `d` items, the pipeline that replays its window on a clash ends in the loop's state, with no window premise. |
| `udepth_checked_correct` | **Self-checked depth d.** If the guard, evaluated on the unguarded run, never fires, that run equals the loop. |
| `depth_exits_commit` | **The depth-d guard as exit.** If the replayed exits of the first `k` iterations are silent, sequential execution with exits is the loop. |
| `tight_exits` | The tight guard's replay records the exit at item 0, so `depth_needs_win`'s stale speculation is not committed. |

### Active storage order does not matter: `LoopSlotOrder.lean`

| Theorem | In plain words |
|---|---|
| `step_transport`, `steps_transport` | A step, and any finite run, of the completion model can be replayed from a permuted list of active entries, with the same result vector. No freshness premise is needed. |
| `sweep_transport` | A sweep in physical order may start from any abstract order of the same entries; the endpoints agree up to `Rel`. |
| `step_results` | What a step can do to the result vector. |
| `unpaired_mutant` | Mutant: permuting the active indices and inputs separately, not as pairs, relates states that a step tells apart. |
| `storage_index_mutant` | Mutant: storage indices cannot replace result indices; after a slot is reused they disagree. |

### Rust's physical slot pool: `LoopSlotPool.lean`

| Theorem | In plain words |
|---|---|
| `Rel.trans`, `PSteps.trans`, `step_len`, `init_freeOk`, `done_steps`, `sweep_steps` | Bookkeeping: relations and runs compose, a step keeps the pool's length, the empty pool satisfies `FreeOk`. |
| `fill_perm`, `clear_split` | Filling a cleared slot appends its entry, up to order; clearing a live slot removes exactly its entry. |
| `pstep_sim`, `psteps_sim` | Under `FreeOk` (the free stack names only cleared slots), one pool step, and any pool run, is an abstract `LoopSlots` step up to `Rel`. |
| `run_sim` | **The pool is the model.** Every pool run from the empty pool is an abstract run from `St.init` up to `Rel`. |
| `sweep_sim` | A readiness sweep keeps `FreeOk` and is an abstract run, whatever the woken flags say. |
| `live_reuse_mutant`, `push_live_mutant` | Mutants: a free stack naming a live slot lets reuse overwrite input 0's entry, which no abstract step relates; pushing a slot without clearing its future breaks `FreeOk`. |

**What it means:** the BRIEF's adjacent premise is right for a pipeline that reads one item ahead,
and a window premise is right for `d` ahead; a run-time guard replaces both premises, and it is
`Exits.lean`'s exit. `LoopSlotPool` connects `join_all_bounded`'s reused storage slots
(`src/graph_rt.rs`) to the completion model. **Limits:** wakes, tokens, panics and the iterator's
own state are not modelled in the pool.

### The adjacent premise is too weak for all-at-entry prefetch: `LoopAdjacent.lean`

| Theorem | In plain words |
|---|---|
| `af_dep`, `ag_frame` | The three-item example meets its footprints: a prefix depends only on the locations it declares read, and a rest leaves every location it does not declare written. |
| `adjacent_not_enough` | **The adjacent premise is not enough.** Every item's writes miss the next item's reads, and every loop field holds except `indep`, yet psync's all-at-entry prefetch and the loop as written differ. So the all-at-entry schedule needs `∀ i < j`, not only adjacent items. |

### The depth-one pipeline: `LoopPipe.lean`

| Theorem | In plain words |
|---|---|
| `upd_self`, `pipeSpec_fst` | Bookkeeping: the ghost buffer never reaches the state, so the spec's state is the plain loop's from any buffer. |
| `pipe_correct` | **Depth one is correct.** If the buffer starts with the first item's read, and no item writes what the next item reads, the pipeline that issues `read (i+1)` before `body i` ends in the loop's state. |
| `pipe_adjacent_ok` | On `adjacent_not_enough`'s input, where the all-at-entry run differs from the loop, the depth-one pipeline agrees with it. |
| `pipe_needs_adj` | Mutant: item 0's rest writes the total that item 1's prefix reads, so the adjacent premise fails and the pipeline differs from the loop. |

### Reads issued only inside the loop: `LoopPipeIssue.lean`

| Theorem | In plain words |
|---|---|
| `issue_step_agree`, `issue_run_agree` | The pipeline that issues `read (i+1)` only when `i + 1 < n` keeps the same state as `LoopPipe`'s, and the same buffer below `n`. |
| `issue_correct` | So it ends in the loop's state, with no premise about a read past the loop. |

### A depth-d window: `LoopPipeDepth.lean`

| Theorem | In plain words |
|---|---|
| `depth_one`, `slot_frame`, `depthSpec_fst` | Bookkeeping: depth one is `LoopPipe`'s step; a slot in the window keeps its value across a body that the window premise keeps away from it; the ghost buffer never reaches the state. |
| `depth_correct` | **Depth d is correct.** If the prologue reads the first `d` items, and no body writes what a read in its window (`i < j ≤ i + d`) depends on, the pipeline ends in the loop's state. Depth one is the adjacent premise; depth `n` is psync's `Cfg.indep`. |
| `depth_needs_win` | Mutant: `LoopAdjacent`'s items at depth two satisfy the adjacent premise but not the window premise, and the pipeline differs from the loop. |

### A guard at depth one: `LoopPipeGuard.lean`

| Theorem | In plain words |
|---|---|
| `gSpec_fst`, `ofPCfg_step`, `uStep_silent`, `silentU_silent` | Bookkeeping: the ghost buffer never reaches the state; a `LoopPipe` configuration gives a guarded one; a silent guard leaves the unguarded step unchanged. |
| `gpipe_correct` | **Guarded depth one.** From the read issued before the loop, the pipeline that re-reads when its guard reports a clash ends in the loop's state, with no read or write sets. |
| `gpipe_mutant_ok`, `gpipe_mutant_fires` | On `pipe_needs_adj`'s mutant the guarded pipeline agrees with the loop, and the guard is needed: after item 0's body the prefetch for item 1 is stale. |
| `upipe_silent_correct` | If the guard never fires, the unguarded run equals the loop. |
| `upipe_checked_correct` | **Self-checked speculation.** If the guard, evaluated on the unguarded run itself, never fires, that run equals the loop. |
| `mutant_not_silent`, `mutant_not_silentU` | On `LoopLane`'s mutant the guard must fire at item 0, and the self-check fails there too. |

### The guard is an exit: `LoopPipeExit.lean`

| Theorem | In plain words |
|---|---|
| `pipeX_runAll`, `firstExit_append_none`, `pipeX_silentU` | Each iteration is an `XOp` whose exit is the guard; a replay whose exits are silent is the self-check `SilentU`. |
| `pipe_exits_commit` | **The guard as exit.** If the replayed exits of the first `k` iterations are silent, `Exits.lean`'s rule commits the speculation: sequential execution with exits is the loop. |
| `mutant_exits` | On `LoopLane`'s mutant the replay records the exit at item 0. |

### The depth-d guard is an exit: `LoopPipeDepthExit.lean`

| Theorem | In plain words |
|---|---|
| `gdSpec_fst`, `ofDCfg_step`, `dU_silent`, `dSilentU_silent`, `dpipeX_runAll`, `dpipeX_silentU` | Bookkeeping, as at depth one: a silent replay of the iterations' exits is `dSilentU`. |
| `gd_correct` | **Guarded depth d.** From a prologue that reads the first `d` items, the pipeline that replays its window on a clash ends in the loop's state, with no window premise. |
| `udepth_checked_correct` | **Self-checked depth d.** If the guard, evaluated on the unguarded run, never fires, that run equals the loop. |
| `depth_exits_commit` | **The depth-d guard as exit.** If the replayed exits of the first `k` iterations are silent, sequential execution with exits is the loop. |
| `tight_exits` | The tight guard's replay records the exit at item 0, so `depth_needs_win`'s stale speculation is not committed. |

### Active storage order does not matter: `LoopSlotOrder.lean`

| Theorem | In plain words |
|---|---|
| `step_transport`, `steps_transport` | A step, and any finite run, of the completion model can be replayed from a permuted list of active entries, with the same result vector. No freshness premise is needed. |
| `sweep_transport` | A sweep in physical order may start from any abstract order of the same entries; the endpoints agree up to `Rel`. |
| `step_results` | What a step can do to the result vector. |
| `unpaired_mutant` | Mutant: permuting the active indices and inputs separately, not as pairs, relates states that a step tells apart. |
| `storage_index_mutant` | Mutant: storage indices cannot replace result indices; after a slot is reused they disagree. |

### Rust's physical slot pool: `LoopSlotPool.lean`

| Theorem | In plain words |
|---|---|
| `Rel.trans`, `PSteps.trans`, `step_len`, `init_freeOk`, `done_steps`, `sweep_steps` | Bookkeeping: relations and runs compose, a step adds or removes exactly one active entry, the empty pool satisfies `FreeOk`, and a completion or a sweep is a pool run. |
| `fill_perm`, `clear_split` | Filling a cleared slot appends its entry, up to order; clearing a live slot removes exactly its entry. |
| `pstep_sim`, `psteps_sim` | Under `FreeOk` (the free stack names only cleared slots), one pool step, and any pool run, is an abstract `LoopSlots` step up to `Rel`. |
| `run_sim` | **The pool is the model.** Every pool run from the empty pool is an abstract run from `St.init` up to `Rel`. |
| `sweep_sim` | A readiness sweep keeps `FreeOk` and is an abstract run, whatever the woken flags say. |
| `live_reuse_mutant`, `push_live_mutant` | Mutants: a free stack naming a live slot lets reuse overwrite input 0's entry, which no abstract step relates; pushing a slot without clearing its future breaks `FreeOk`. |

**What it means:** the BRIEF's adjacent premise is right for a pipeline that reads one item ahead,
and a window premise is right for `d` ahead; a run-time guard replaces both premises, and it is
`Exits.lean`'s exit. `LoopSlotPool` connects `join_all_bounded`'s reused storage slots
(`src/graph_rt.rs`) to the completion model. **Limits:** wakes, tokens, panics and the iterator's
own state are not modelled in the pool.

## The certificate checker: `Cert.lean`

| Theorem | In plain words |
|---|---|
| `Cert.hiding_nil` | Hiding no observed place leaves a certificate unchanged. |
| `split_spec` | Splitting a list at an element gives the parts around it. |
| `reorderable_sound`, `pairwiseOK_sound` | The checker's two tests are sound: an accepted reordering and an accepted level are correct, if the certificate's independence is real. |
| `execs_runs`, `map_flatten_flatten` | A run of the certificate's levels is a run in the sense of `levels_correct`. |
| `check_sound` | **The checker is sound.** If the certificate's independence implies real independence, and `check` accepts it, every run of the schedule, in any interleaving of each level, ends as the program run in order. It holds for memory and for the world alike. |
| `profilePage_ok`, `holesOK_ok` | The checker accepts the book's running example and a certificate with unknown segments. |
| `profilePageWrong_rejected`, `holesClash_rejected` | It rejects a wrong schedule of the same function, and a clash through an unknown segment. |

**What it means:** the generated theorems of `Certs.lean`, one per rewritten region, need only
`decide`: Lean runs `check` on the certificate. `check_sound` turns each `true` into the statement
that the schedule is correct. **Premise:** the certificate's places are complete, which the next
section proves for compiled code.

## Compiled code: `Footprint.lean`, `CharonDrain.lean`, `LoopFootprint.lean`

The model is a small MIR: places (a local and a path of projections), statements, calls, and a
*summary* per function, the places it may read and write. A program is **valid** when every summary
covers its function's body.

| Theorem | In plain words |
|---|---|
| `lpre_iff`, `pre_iff`, `pre_refl`, `pre_trans`, `lpre_total` | Places and prefixes: the decidable test means "is a prefix of", which is reflexive and transitive, and two paths with a common extension are prefix-related. |
| `under_of_covers`, `under_append`, `under_mono`, `under_single` | The places under a list of places, and how covering preserves them. |
| `subst_comp`, `pre_subst`, `covers_map`, `Op.reads_subst`, `fp_subst` | Substituting a call's arguments into the callee's summary keeps prefixes and coverage. |
| `call_covers` | In a valid program, a call's footprint covers the callee's body with its arguments substituted. |
| `frame` | **Frame:** a statement changes no place outside its writes. |
| `dep` | **Dependence:** two memories that agree on everything a statement touches still agree after it. |
| `under_touched_of_write` | What a statement writes, it touches. |
| `overlap_common`, `enc_ext`, `write_place`, `touch_place`, `anyOverlap_of`, `overlapPl_of_common` | A real write or read lies under some place of the certificate node that covers it, so overlapping real footprints show as overlapping certificate places. |
| `hind_of_cover` | **The checker's premise, proved:** if each certificate node covers its statement's footprint, the certificate's independence implies disjoint real footprints. |
| `mir_schedule_sound` | **Certified schedules of MIR, with nothing assumed about footprints:** for a valid program and covering certificate nodes, if `check` accepts, every run of the schedule ends with the memory of the statements in order. |
| `apart_sound`, `disjoint_of_disjointB`, `disjoint_nop_left`, `disjoint_nop_right`, `stmtAt_nop` | A decidable test, `hindB`, that two statements' footprints are apart. |
| `hind_of_hindB` | When `hindB` accepts, the certificate's independence implies disjoint footprints. |
| `cert_schedule_sound` | **A generated certificate against the compiled statements:** valid summaries, `hindB` and `check` together prove the schedule. |
| `covers_of_coversB`, `Program.valid` | The decidable link check implies validity. |
| `prog_valid`, `callersCert_ok`, `callers_cover`, `callers_sound`, `callers_hindB` | A worked example: a `drain` function and its callers pass every check, so their schedule is proved. |
| `prog_wrong_invalid` | Counterexample: a summary that forgets a write fails the link check. |
| `callers_shared_hindB` | Counterexample: two calls sharing a field are caught by `hindB`, although the certificate called them independent. |
| `prog_valid`, `cert_ok`, `cert_covers`, `schedule_sound` (`CharonDrain.lean`) | **End to end on a real crate:** `drain`, compiled by rustc and translated by Charon, passes the link check, its certificate checks and covers its statements, and its callers' calls in one level equal the calls in order, for every memory. |

### Loops against compiled code: `LoopFootprint.lean`

A loop's premise (`LoopRegion.hind`) is about two *different* items, and there are unboundedly
many. The body is compiled once. Item `i`'s copy of a statement reads the item local as element `i`
of the collection, and gives each local bound in the body a copy of its own. `loopHindB` compares
two places of the one compiled body as two different items' copies would.

| Theorem | In plain words |
|---|---|
| `lpre_cons_ne`, `overlapPl_inst`, `apartB_inst`, `touched_subst`, `disjoint_inst` | Two different items' copies of places the template keeps apart do not overlap, and statements the template keeps apart have disjoint footprints in every pair of different items. |
| `hind_of_loopHindB` | **The loop's premise, decided:** when `loopHindB` accepts the compiled body, every pair of different items' prefixes, rests and carried parts is independent, as `LoopRegion.hind` needs. |
| `exPre_apart`, `exTemp_apart` | Examples: two items' prefixes that touch their own items, or each their own temporary, are apart. |
| `exRest_shared`, `exPre_writes_collection`, `exTemp_shared` | Counterexamples the check refuses: two rests writing one total, a prefix writing the collection itself, and a temporary shared by all items. |
| `exRest_pre_apart`, `exRest_preReadsTotal_refused`, `loopHindB_refuses_prefetch_conflict` | **The prefetch mutant:** the rewrite runs item `i+1`'s prefix before item `i`'s rest. A prefix that reads the total every rest writes would prefetch a stale total; with the rests-pass-prefixes pair (`rp`) on, `loopHindB` refuses it whatever the other pairs say. The control prefix, which reads only its own item, is accepted. |
| `exStale_inOrder`, `exStale_prefetched`, `exStale_witness`, `exPre_schedules_agree` | **The refusal is not vacuous:** run on one store, the mutant's two schedules give item 1 different results, 15 in item order and 10 prefetched (the stale total). With the control prefix the two schedules agree. Scope: one store, one pair of items. |
| `map_segK_of_not_mem`, `keyPl_subst`, `Op.reads_keyed`, `fp_keyed`, `lpreK_of`, `overlapPl_instK`, `apartB_instK`, `fp_instK`, `disjoint_instK` | **Keys inside a path:** an item's key may sit in the middle of a place (a service's object named by the item). A key mark in the template stands for it, and each item's copy puts its own key there, so different items' keys do not overlap. |
| `hind_of_loopHindK`, `Program.noKey` | The loop's premise with keys, decided by `loopHindK`, for summaries that never use the key mark, which `noKeyB` checks. |
| `exKeyed_apart` | Example: two items' writes at their own keys are apart. |
| `exKeyed_whole`, `exKeyed_constant` | Counterexamples: a read of the whole service, or a write at a constant key, may meet some item's key, and is refused. |

The certificates of real loops that use these checks (`l1`–`l18`) are generated, with one
`lN_loopHindB` per loop and a `prog_noKey` per file, in `CharonGraph.lean`, `CharonChains.lean`,
`CharonLate.lean` and `CharonLoops.lean`. [Certified schedules](./certificates.md) lists them.

**What it means:** for code the driver can see, the checker's premise is a theorem, not an
assumption. The compiler driver writes the summaries, the link check validates them, and a
certificate's places then cover what the compiled code really touches. **Premise:** the small MIR
models the compiled code's memory behaviour (Charon's translation closes that gap for
`CharonDrain.lean` only). What the driver cannot see (function pointers, other crates' statics,
`dyn` without an implementation in the build) is listed in [Certified
schedules](./certificates.md).

## Compiled loop footprints: `LoopFootprint.lean`

A loop body is compiled once, but runs for many items. The model gives item `i` its own
collection element and body locals. For example, `_3.1` in item 0 becomes `_2[0].1`, while
item 1 uses `_2[1].1`. Shared locals stay shared. The template check can therefore establish
independence for every pair of different items without enumerating a fixed item count.

| Theorem | In plain words |
|---|---|
| `lpre_cons_ne` | Paths starting with different item indices cannot be prefixes of one another. |
| `overlapPl_inst` | If the template overlap test rules out a clash, places instantiated for different items do not overlap. |
| `apartB_inst` | The same fact for lists of places. |
| `touched_subst` | Substituting places in a statement substitutes its touched places too. |
| `disjoint_inst` | An accepted template statement pair has disjoint footprints when instantiated for different items. |
| `hind_of_loopHindB` | **The loop independence premise, proved:** an accepted template check supplies the independence required by the loop certificate, in the memory model with valid summaries. |
| `exPre_apart` | The example prefixes access separate items and pass the check. |
| `exRest_shared` | The example rests both write a shared total and fail the independence check. |
| `exPre_writes_collection` | A prefix writing the whole collection clashes with another item's prefix. |
| `exTemp_apart` | A temporary private to each item preserves independence. |
| `exTemp_shared` | Treating that temporary as shared fails the check. |
| `exRest_pre_apart` | Control: the example rest's total is not read by the example prefix, so a rest and a later item's prefix are apart. |
| `exRest_preReadsTotal_refused` | The prefetch mutant: a prefix reading the running total clashes with the rest that writes it. |
| `loopHindB_refuses_prefetch_conflict` | Any certificate that lets rests pass prefixes (`rp`) rejects the mutant body, whatever its other pairs say. |
| `exStale_witness` | Executed, the mutant's prefetch changes item 1's result (15 in order, 10 prefetched). |
| `exPre_schedules_agree` | Control: with the prefix that reads only its own item, both schedules agree on that store. |
| `map_segK_of_not_mem` | Replacing a key marker leaves a path without that marker unchanged. |
| `keyPl_subst` | Key replacement commutes with argument substitution when the substituted path has no key marker. |
| `Op.reads_keyed` | Replacing an operand's keys replaces its read places in the same way. |
| `fp_keyed` | Key replacement transforms a statement's footprint as expected, provided callee summaries contain no key marker. |
| `lpreK_of` | If paths for two different items are prefix-related, the conservative template key test detects that possibility. |
| `overlapPl_instK` | A negative keyed overlap test rules out overlap between different items' instantiated places. |
| `apartB_instK` | The same fact for lists of keyed places. |
| `fp_instK` | Instantiating both item locals and keys transforms the footprint accordingly, when summaries contain no key marker. |
| `disjoint_instK` | An accepted keyed statement pair has disjoint instantiated footprints for different items, under that summary condition. |
| `hind_of_loopHindK` | **The keyed loop premise, proved:** the keyed template check supplies the loop's independence premise with valid summaries that contain no key marker. |
| `Program.noKey` | The program's decidable key-marker check establishes the summary condition. |
| `exKeyed_apart` | Writes to separate item keys pass the independence check. |
| `exKeyed_whole` | Reading the whole service clashes with an item-keyed write. |
| `exKeyed_constant` | A constant key may equal an item's key, so the check refuses to assume independence. |

**What it means:** `LoopRegion.ofStmts` and `LoopRegion.ofStmtsK` combine these footprint
checks with the loop certificate check to construct a certified loop region. **Premises:**
summaries cover their bodies, the instantiated statements model the compiled loop, body locals
are private as specified, and different model items represent distinct real elements or keys.
The keyed model represents item `i`'s key as `K + 1 + i`; it does not prove that arbitrary
service keys in a real input are distinct. A service's commutativity specification also remains
an assumption about that service.

## Compiled loop examples: `CharonGraph.lean`, `CharonChains.lean`, `CharonLate.lean`, `CharonLoops.lean`

These examples apply the keyed check to translated loop bodies. Despite their names ending in
`loopHindB`, the example theorems below evaluate `loopHindK`. Each uses the certificate with its
listed observed places hidden; it does not establish independence for those omitted places.

| Theorem | In plain words |
|---|---|
| `prog_noKey` (all four files) | Every summary in each example program passes the key-marker check for marker `99999`. |
| `l1_loopHindB`, `l2_loopHindB`, `l3_loopHindB`, `l5_loopHindB`, `l6_loopHindB`, `l7_loopHindB`, `l8_loopHindB`, `l9_loopHindB`, `l10_loopHindB` (`CharonGraph.lean`) | The keyed footprint check accepts each listed graph example's compiled loop blocks, with its observed places hidden. |
| `l11_loopHindB`, `l12_loopHindB`, `l13_loopHindB` (`CharonChains.lean`) | The same check accepts the three chain example loops. |
| `l14_loopHindB` (`CharonLate.lean`) | The same check accepts the extension-fetching loop. |
| `l15_loopHindB`, `l16_loopHindB`, `l17_loopHindB`, `l18_loopHindB` (`CharonLoops.lean`) | The same check accepts the file-availability, schema-inference, commit and routing loops. |

### Replaying a compiled loop: `CharonReplayEq.lean`, `CharonReplayOwEq.lean`, `CharonReplayOwLoop.lean`

These files run the translated `replay` functions of `scripts/charon/replay` and `replay_ow` in the
compiled-code semantics, and check them against the loop as written. `CharonReplayEq.lean` folds
three results into one accumulator; `CharonReplayOwEq.lean` writes each result to its own slot.

| Theorem | In plain words |
|---|---|
| `replay_all_ok` (`CharonReplayEq.lean`) | When every result is `Ok`, the compiled replay leaves the fold of the three values, keeps the error and returns 0. |
| `replay_err1` (`CharonReplayEq.lean`) | When the second result is the first error, only the first value is added, the error is that payload and it returns 1. |
| `mutant_breaks_fold` | Mutant: redirect the rest to write the slot the next iteration reads, and the result is no longer the fold. |
| `replay_all_ok`, `replay_err0`, `replay_err1`, `replay_err2` (`CharonReplayOwEq.lean`) | Each slot gets its value up to the first error; later slots keep their old values, and the error payload and return code are the first error's. |
| `mutant_loses_slot0` | Mutant: aim every slot at `s_0`, and slot 0's value is overwritten. |
| `guardedSlot_zero`, `guardedSlot_nonzero` | One guarded slot: a failing guard exits with its payload and copies nothing; a passing one copies exactly its slot and continues. |
| `upTo_frame` | Slots write only their own outputs, so every guard and payload stays the snapshot's. |
| `guardedUpTo_pass`, `guardedUpTo_prefix`, `guardedReplay_prefix` | Guarded slots run one after another as statements with exits: passing guards commit the plain prefix, and the first failing guard stops there with its payload; the last is the three-slot instance. |
| `unguarded_not_prefix` | Mutant: without the guard, the sequence does not stop at the failing slot. |
| `slot_indep`, `slot_overlay` | Different slots are independent, and each slot's write is an overlay in the sense of the loop proofs. |
| `replay_ow_runAll`, `replay_ow_exit` | **The compiled replay equals the guarded loop:** with all results `Ok` it is all three slot copies; with a first error at `j` it is the copies before `j`, plus the exit. |
| `replay_ow_exit_not_next` | Counterexample: when slot 0 fails, the replay differs from committing slot 0 as well, so the failing slot's copy must be dropped. |
| `replay_ow_seqX` | The compiled replay agrees with sequential code with exits on its three output slots. |
| `allOnS0_dependent` | Mutant: slots that all write `s_0` are not independent. |

**What it means:** these concrete footprint checks can feed `LoopRegion.ofStmtsK`, together
with each loop's certificate check and the program's summary-validity proof, for any model item
count. **Premises:** the translations and declared external-call specifications faithfully model
the code, and hidden observed state is outside the claimed comparison. Passing a finite
Boolean check proves its model statement; it does not validate a live service's behaviour.

## One theorem for the program: `Family.lean`, `Lane.lean`

| Theorem | In plain words |
|---|---|
| `yoga` | If each step of a plan agrees with the original, and each step that ran agrees with the plan, every run of `n` steps equals the original's. |
| `yoga_inv` | The same, when steps need agree only on states the specification reaches (an invariant). Loops need this form. |
| `family`, `family_inv` | The family theorem: for every configuration, the implementation's whole run equals the specification's, from every starting world, given only the two step facts. |
| `SysInv.runAll_pres`, `SysInv.sub_runAll` | A system with an invariant keeps it along any run, and can be seen as a system on the states that satisfy it. |
| `Region.agree`, `Region.agree_sys` | **The adapter:** `check_sound` restated as a step fact, for any execution the world chooses. |
| `psync_family` | **The theorem for psync:** for a program of certified regions, any interleavings, and compiled code that runs its plans, `n` region runs of the compiled code end where the program as written ends. |

**What it means:** the per-region results compose. A function made of many rewritten regions,
called many times, behaves as written. **Premise:** the compiled code runs the plans the
certificates describe. `cargo psync check` confirms this from the compiled code
([Checking rewrites](./check.md)); it is premise P5.

## What psync cannot promise: `Shared.lean`, `Snapshot.lean`

| Theorem | In plain words |
|---|---|
| `sequential_sees_a_write` | Two clients, each writing one key and then reading the other's: run as written, at least one always sees the other's write. |
| `overlapped_both_old` | Counterexample: with one client's two calls overlapped, both can read the old values. |
| `lb_sequential`, `lb_overlapped` | The same for the *load buffering* shape: as written, both reads can never see the writes; overlapped, they can. |
| `mp_sequential`, `mp_overlapped` | And for *message passing*: as written, a reader that sees the flag sees the data; overlapped, it may not. |
| `view_agree`, `exec_agree` | Two starting stores that agree on every key a region reads give the same run. |
| `guarded_refines` | **Snapshot with a guard:** if every key read still has its version at commit time, the run equals the region run atomically at that moment. |
| `unguarded_loses_update` | Counterexample: without the guard, an increment loses another client's update. |

**What it means:** overlapping two calls on one service is invisible to the function, but not
always to other clients. These litmus tests are why psync reports premise P11a for every such
overlap, and why `snapshot(..)` validates before it commits
([The shared world](./shared-world.md)). **Premise:** the service exposes versions that change on
every write, and its conditional write is atomic.

## The tutorial: `Tutorial.lean`

`double_21`, `double_eq`, `applyAll_append`, `swap2`, `set_comm`, `both_small`, `four_even`,
`even_double`, `applyAll_nil`, `set_set` and `identities_harmless` are the examples and exercise
answers of the [proofs chapter](../foundations/proofs.md). They prove small facts (doubling,
running lists of steps, writes to different places commuting), each a miniature of a theorem
above, and support nothing else.

## What is not proved

- **The generated Rust.** The theorems are about models of schedules. rustc type-checks and
  borrow-checks the generated code, and `cargo psync check` confirms that it follows the plan, but
  no theorem is about Rust's semantics.
- **The token analysis.** The macro's reads and writes from tokens are not proved complete. The
  compiler's facts and the link check stand in for them where the driver can see the callee.
- **The models of services.** HTTP, S3 and Kubernetes are modelled from their documentation.
- **The executor and the runtime support.** They are tested, not proved.

[What is checked, what is assumed](../internals/soundness.md) lists every premise with what
covers it.

## Exercises

1. A colleague says "psync proves its generated Rust correct". What is proved, and what stands in
   for a proof about the Rust?
2. In one level, chain A ends in `fetch(..).await?` and chain B, later in program order, writes a
   row. Which counterexample theorem says this schedule would be wrong, and what in psync refuses
   it?
3. Your function overlaps a write to key `x` and a read of key `y` on one Redis. Another client does
   the same with the keys swapped. Which theorem says what both clients can now observe, and what
   does psync do about it?
4. A theorem is proved, and Lean prints only the standard axioms. Why does this chapter still pair
   it with a counterexample?

<details>
<summary>Answers</summary>

1. The theorems are about models of schedules: run in any interleaving psync allows, a schedule
   ends where the program as written ends. No theorem is about Rust's semantics. rustc type-checks
   and borrow-checks the generated code, and `cargo psync check` confirms that it follows the plan
   Lean checked.
2. `exits_need_specsafe`: if a statement after the first exit writes, the result differs from
   sequential code. The rule *exit before a write* keeps B's write after A's exit is decided, and
   the driver's `speculative-write` check confirms it in the compiled code.
3. The litmus theorems of `Shared.lean`: `overlapped_both_old` shows both clients can read the old
   values, which `sequential_sees_a_write` rules out for code run as written. psync reports premise
   P11a for the overlap, and `snapshot(..)` with a guarded commit (`guarded_refines`) repairs it,
   if the service versions every write and writes conditionally and atomically.
4. A true theorem can say less than you think, for example if a premise can never hold. The
   counterexample shows the premise is needed: drop it, and the conclusion fails for a concrete
   program. It is also the reason psync has the rule or check that meets the premise.

</details>

## What you can now decide yourself

- Whether a guarantee you rely on is proved, tested or assumed: find its theorem here, then its
  premise.
- Which premise to check when you write a declaration, a spec or a hint: the one in the section of
  the theorem it feeds.
- What a counterexample theorem tells you: the rule psync follows that would be wrong without it.

## Where to start reading

- Amir Pnueli, Michael Siegel and Eli Singerman, *Translation validation*, TACAS 1998: checking each
  output of a compiler instead of the compiler.
- Austin Clements, Frans Kaashoek, Nickolai Zeldovich, Robert Morris and Eddie Kohler, *The
  scalable commutativity rule*, SOSP 2013: commutativity of interfaces, the idea behind `World.lean`.
- Leonardo de Moura and Sebastian Ullrich, *The Lean 4 theorem prover and programming language*,
  CADE 2021: the checker all of this rests on.

Forward from Pnueli et al., papers on *certified* or *proof-carrying* compilation lead to the
certificate design. [The literature, mapped](../literature.md) places these lines among the others.
