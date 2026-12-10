# What is checked, what is assumed

psync's analysis is token-level. It sees no types, no name resolution and no function bodies other
than the one it rewrites. This chapter states exactly which properties come from the compiler,
which from psync's rules, and which you assume when you add the attribute.

## Definitions

- A property is **checked** when a tool refuses the program without it: rustc, `cargo psync
  check`, or a gate at run time.
- It is **guaranteed** when psync's rules produce it whenever their inputs are right: the edges
  it draws from what the token analysis sees.
- It is **assumed** when nothing checks it, and the rewrite is correct only if it holds. A
  **premise** is an assumption stated by name (P11a, `files = "distinct"`), so that a report can
  say where it is relied on.
- It is **machine-checked** when a proof assistant (here Lean 4) has verified its proof.

## Checked by rustc

The generated code is ordinary Rust, compiled with the rest of your crate.

- **Memory safety and data-race freedom.** Two concurrent branches that need the same `&mut` fail
  to compile (E0499/E0502). A missed write dependency through a unique borrow cannot race. It is a
  compile error.
- **Types.** Every hoisted binding, handed-back tuple and replayed exit is type-checked. Because
  `Rethrow` goes through your own `?`, the error conversion is the original one.
- **`Send`/`Sync`.** If your function's future had to be `Send`, the rewritten one does too, or it
  does not compile.
- **Lifetimes.** Borrows made by branches end at the join, which rustc verifies.

## Guaranteed by psync's rules

These hold as long as the token analysis sees the dependency:

- **Def-use order.** A statement that uses a binding runs after the statement that made it.
- **Write conflicts by path.** Two statements touching overlapping paths, one of them writing,
  keep their order. That covers assignment, `&mut`, a mutating method on a `mut` binding or `&mut`
  handle, and an ordered method (`send`, `write`, `next`, ...) on any receiver.
- **Effect order.** Ordinary statements never pass each other.
- **Format strings.** A name a format string reads is a use: an implicit argument (`{n}`,
  `{n:?}`) and a width or precision parameter (`{v:w$}`, `{:.p$}`). The literal is read with
  std's format-spec grammar; one that does not parse counts every name after a `{` or before a
  `$`.
- **Moves.** A name passed whole to a call (`f(x)`) may be moved, since the tokens do not say
  whether its type is `Copy`. It keeps its order with any other use of `x` that is not also such
  an argument.
- **Macros.** psync reads the arguments of the macros it knows (`format!`, `println!`, `write!`,
  `assert!`, `vec!`, `matches!`, `dbg!`, log's and tracing's, sqlx's `query!`) as expressions, so
  the calls inside them have their effects. Any other macro, or a known one whose arguments do not
  parse, is an unknown write and keeps its order; `write!(w, ..)` writes `w` and is an unknown
  write too.
- **Exits.** `?`, `return`, `break` and `continue` are performed in program order, each only after
  every statement before it has run. The function exits at the same place, with the same value.
  `replay_correct` in `verify/Schedule.lean` proves this rule.
- **Fixed positions.** Locks and permits held past their statement, sleeps, clock reads and
  `#[psync::seq]` statements never move, and nothing moves across them.
- **Loops.** A prefetched prefix touches only per-iteration data, and the rest of the body runs in
  order. Fission is applied only when its halves share no carried state.

## Assumed by you

When you add `#[psync::graph]`, you assert:

1. **Declared reads tolerate speculation.** Awaited calls that psync recognizes as writes never
   run before an earlier exit (see [Side effects](../safety/effects.md)), and neither do calls it
   cannot classify: since 2026-11-28 they are ordered writes to anything. A call *declared* to
   read (`effects(read(..))`, `calls = read`, a [spec](../guide/specs.md)) may run when sequential
   code would have stopped at an earlier exit, and in loops every item's prefix runs, even after
   an earlier item fails. `verify/Conflict.lean` proves the conflict rule sound given that
   every "read" changes nothing; this assumption is that fact. `#[psync::graph(guess)]` brings
   back the old one, that verb-less calls read, with a warning.
2. **Different handles are different resources.** Two calls through different receivers
   (`self.cache`, `self.db`) may run at the same time. That includes two handles to the same
   server, and interior mutability behind `&self`. A `RefCell` borrowed twice at once panics. It
   does not race.
3. **Names mean what they say.** `get`, `list` and `head` read; `put`, `delete` and `create` write;
   on `mut` receivers, read-only prefixes like `get` and `is_` are taken as reads.
4. **Loop items name different objects.** A write target computed from the loop item is assumed to
   differ between iterations. For files whose path can be evaluated ahead this is checked at run
   time, and with a duplicate the loop runs as written ([Loop rewriting](./loops.md#checking-per-item-files)).
5. **Hints are true.** `#[psync::independent]`, `#[psync::fresh]`, `#[psync::speculate]` and
   `calls = ..` turn checks off.
6. **Implicit panics are not exits, without facts.** Explicit panics (`unwrap`, `expect`,
   `panic!`, `assert!` and the like) count as exits, so no write runs beside an earlier one. A
   panic the tokens do not show (an index out of bounds, an overflow, a callee that panics) is
   not seen, so a write may run beside it. `cargo psync check` reports such a write, and with
   [compiler facts](../safety/facts.md) the macro keeps it in place.
7. **Paths name files as spelled, only under `path_text`.** By default the macro compares files
   by identity, and keeps in order a pair it cannot compare
   ([Owned files](./schedule.md#owned-files-files-not-spellings)). `cargo psync check` and the
   certificates make the same assumption only where `psync.toml` declares `files = "distinct"`,
   say so in a note, and refuse it under `consistency = "strict"`
   ([Two spellings, one file](../safety/check.md#two-spellings-one-file)).
8. **No other client depends on the order of your calls on a service** (premise P11a). Other
   clients can see it, even for two reads ([The shared world](../safety/shared-world.md)). The
   report says "relies on P11a" wherever this is assumed. `consistency = strict` keeps the order
   instead, and `snapshot(..)` checks it.

*A construal* (it organises this chapter; the mapping is ours). The *Bhagavad Gītā* (18.14)
names five constituents of every action: *adhiṣṭhānaṃ tathā kartā karaṇaṃ ca pṛthag-vidham /
vividhāś ca pṛthak ceṣṭā daivaṃ caivātra pañcamam*. Swami Chinmayananda renders it "the 'seat'
(body), the doer (ego), the various organs-of-perception, the different functions of various
organs-of-action, and also the presiding deity, the fifth" (*The Holy Geeta*, p. 1217). He reads
the presiding deity as the faculty that makes each organ work, "the 'power of vision' of the eye"
(p. 1218). Laid over one call of a rewritten function, the five say where each kind of assurance
comes from:

| constituent | in psync | assured by |
|---|---|---|
| the seat, through which stimuli enter and responses leave | the service the call goes through | its resource specification: assumed, tested against logs |
| the doer | your function and its bindings | rustc: checked |
| the organs of perception | the calls that read | psync's rules, and `cargo psync check` through every callee |
| the organs of action | the calls that write | the same, and no write runs before an earlier exit: proved |
| the presiding faculty | what makes a call mean what it does: the service's semantics | the commutativity specification, proved sound for HTTP, S3 and Kubernetes models |

What the five do not contain is just as useful: **other doers**. The verse counts the
constituents of one action, and psync's world model, built for one function, left out the other
clients of the same service in the same way. Verse 18.16 warns against taking oneself alone for
the doer. In psync's terms, that is assumption 8, checked only under `snapshot(..)`.

## Machine-checked

`verify/Schedule.lean` proves the scheduling argument in Lean 4. It models a program as operations
with footprints (what each may read and write) and shows:

- independent operations commute;
- any interleaving of a level's pairwise-independent chains equals running the chains one after
  another, and so does a whole schedule of levels;
- an order that moves operations earlier only past independent ones equals the program as written;
- operations that write nothing, which are the only ones psync may run past an exit, change
  nothing;
- recording every outcome and replaying the first exit in program order, after everything has
  run, gives the sequential state and exit (`replay_correct`).

So the concurrent execution ends in the state of the sequential program, *provided* two things
hold. The footprints must be right, and psync must draw an edge between every two operations that
are not independent. Those are the analyses' obligations. Tokens cannot discharge them alone,
which is why [`cargo psync check`](../safety/check.md) verifies them against the compiled callees.

The generated Rust is not modeled. rustc checks it. The other Lean files go further: certificates
for each generated schedule (`Cert.lean`, `Certs.lean`), footprints from compiled MIR
(`Footprint.lean`, `CharonFixture.lean`), the conflict rule (`Conflict.lean`), the outside world
(`World.lean`, `Specs.lean`), and other clients (`Shared.lean`, `Snapshot.lean`). [Certified
schedules](../safety/certificates.md) says what each proves.

## Exercises

For each mistake, say what catches it: rustc, psync's rules, `cargo psync check`, or nothing
(one of your assumptions). Then say how to protect against it.

1. Two concurrent chains both call `query` on a `&mut Conn` that a method returned.
2. Two chains call `self.primary.put(k, v)` and `self.replica.get(k)`, two handles to one
   database.
3. `notify_user(id).await` runs before an earlier `?` would have left, and its body sends an
   email.
4. A prefetched loop calls `store.delete(item.key)` for a list with a duplicate key.
5. A loop writes `fs::write(dir.join(name), ..)` for a list with a duplicate name.

<details>
<summary>Answers</summary>

1. rustc: the generated code needs two `&mut` borrows at once and does not compile
   ([`&mut` in two branches](../guide/patterns.md#mut-in-two-branches-does-not-compile)). Fix
   it with `#[psync::seq]`.
2. Nothing: different receivers are assumed to be different resources (assumption 2). Name the
   relation with `effects(..)`, keep the read in place with `#[psync::seq]`, or use one handle.
3. psync's rules, by default: `notify_user` has no verb, so the macro takes it as an ordered
   write to anything, and a write never runs before an earlier exit. Only if the function
   declares it a read (`calls = read`, `effects(read(notify_user))`, or `guess`) can it run early
   (assumption 1). Then `cargo psync check` reads its body, but a library's summary leaves out
   socket traffic, so an email sent through an SMTP or HTTP client is not recorded; it would
   catch a process (say, `sendmail`) or a file write. Don't declare it a read, or mark the call
   `#[psync::seq]`.
4. Nothing: per-item targets of services are assumed to differ (assumption 4). Deduplicate the
   list first, or mark the loop `#[psync::seq]`.
5. psync's rules, at run time: the path is total, so the generated code compares all items'
   paths and runs the loop as written when two are the same file.

</details>

## How this compares with dynamic languages

Tools that reorder awaits in JavaScript rely on a whole-program side-effect analysis. They state
that it is unsound (aliasing, dynamic calls). Then they validate the rewrites with the project's
tests. psync has less information per statement, because it sees tokens rather than a call graph.
But it gets a guarantee those tools cannot have: **every missed `&mut` dependency is caught by the
borrow checker before the program runs.** The remaining assumptions are the ones listed above, and
each can be turned off locally with a hint.

## Tested behaviour

`tests/graph.rs` runs generated code on psync's executor, with I/O simulated by poll counting. It
checks results, peak in-flight counts and poll counts against the sequential schedule:

- trees and chains;
- first error wins, `Option` `?`, `return` order;
- shadowing and `mut`, `&mut self`;
- loop prefetch with a bound, loop-carried state, per-iteration exits;
- guards with field sensitivity, guard inversion, fission and deferred exits;
- `while` with `independent`, nested loops;
- locks (kept and scoped), clock reads;
- `seq`, `fresh`, `independent`;
- `Send` over trait objects.

## What you can now decide yourself

- For any property of a rewrite, where its assurance comes from: rustc, psync's rules, a Lean
  proof, or an assumption you make.
- Which assumptions a hint turns off for one statement, and which `psync.toml` turns on for a
  crate.
- What a passing test suite adds: behaviour checked on runs, not proved for all.

## Where to start reading

- Benjamin Livshits et al., *In defense of soundiness: a manifesto*, Communications of the ACM, 2015: what tools mean by sound, honestly.
- Ellen Arteca, Frank Tip and Max Schäfer, *Enabling additional parallelism in asynchronous JavaScript applications*, ECOOP 2021: an unsound tool that says so.
- George Necula, *Translation validation for an optimizing compiler*, PLDI 2000: checking each output instead.

Forward from the soundiness manifesto, papers that measure what an analysis misses. [The literature, mapped](../literature.md#translation-validation) places this line among the others.
