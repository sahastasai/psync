# The literature, mapped

psync answers one question: **when may the waits of a sequential program overlap, without anyone
being able to tell?** That question is old, and it has been asked about processors, compilers,
databases, file systems and languages. Each line of work below answers one part of it. This
chapter says which part, names the papers to start from, and says where in this book psync takes
the answer up. Read it once now for the shape, and come back when a chapter sends you here.

## Four words first

- A **program order** is the order in which a program, as written, does things.
- Two steps are **independent** when running them in either order gives the same result. That
  is the result *as seen by someone*, and the someone matters.
- An **observer** is whoever can see the result: the rest of the function, the server it calls,
  another client of that server, or a person reading a log.
- A rewrite is **correct** when no observer can tell it from the original. Most of the
  literature is about a particular observer, and about what that observer can and cannot see.

Each line of work fixes an observer and asks what may be reordered without that observer
noticing.

## The map

| Line of work | Its question | Observer | In this book |
|---|---|---|---|
| Dependence and traces | Which reorderings of a program's steps leave its own results unchanged? | the program itself | [Basic concepts](./guide/concepts.md), [Dependencies and dataflow](./foundations/dataflow.md), [The graph and the schedule](./internals/schedule.md) |
| Commutativity | When do two operations on an object give the same result in either order? | the object, through its interface | [What psync guarantees about the outside world](./safety/world.md) |
| Futures and async | How do you write "start this now, use the result later", and keep the program readable? | the programmer | [Basic concepts](./guide/concepts.md), [Early exits](./guide/exits.md), [The executor](./guide/executor.md) |
| Speculation and external synchrony | May work start before it is known to be needed, if its effects are held back until it is? | the outside world | [Early exits](./guide/exits.md), [Loops](./guide/loops.md), [Phase II design](./phase2/design.md) |
| Concurrency control and memory models | How do many clients share one store, so that each sees a world it could have seen alone? | other clients | [The shared world](./safety/shared-world.md) |
| Effect systems | What does a call do to the world, and can that be written down and checked? | the type checker | [Effects and summaries](./foundations/effects.md), [Side effects](./safety/effects.md), [From MIR to summaries](./internals/compiler.md) |
| Translation validation | Instead of proving the compiler correct, can each thing it produced be checked? | a proof checker | [Proofs](./foundations/proofs.md), [Certified schedules](./safety/certificates.md) |
| Rewriting client code for I/O | Can a tool find the waits worth overlapping in ordinary client code, and rewrite it? | the end user, who sees latency | [What is new, and what is not](./novelty.md), [Sixteen real-world shapes](./case-studies/graph-suite.md) |

The rest of this chapter takes the lines one at a time.

## Dependence and traces

*Which reorderings of a program's steps leave its own results unchanged?* Two steps conflict
when one writes something the other reads or writes. Every other pair may swap. The **dependence
graph** keeps only the conflicting pairs, and any order that respects it gives the same result.
**Trace theory** turns this into algebra: words over an alphabet, with some letters declared to
commute, are equal when one can be turned into the other by swapping commuting neighbours.

Start with:
- A. J. Bernstein, *Analysis of programs for parallel processing*, IEEE Transactions on
  Electronic Computers, 1966. The read and write set conditions for running two blocks in
  parallel.
- Jeanne Ferrante, Karl Ottenstein and Joe Warren, *The program dependence graph and its use in
  optimization*, ACM TOPLAS, 1987. Data and control dependence in one graph.
- Antoni Mazurkiewicz, *Trace theory*, in Advances in Petri Nets, LNCS 255, 1987. Equivalence of
  executions up to swapping independent steps.

psync builds a dependence graph per region, from tokens or from MIR, and its Lean proofs are
trace-theoretic: a schedule is correct because it is a commuting rearrangement of program order.

## Commutativity

*When do two operations on an object give the same result in either order?* A read and a write
of different addresses commute. But so may two writes: two increments of a counter commute, as
far as anyone who only reads the counter can tell. Commutativity is therefore defined relative to
an *interface*: what an observer can see of the object.

Start with:
- William Weihl, *Commutativity-based concurrency control for abstract data types*, IEEE
  Transactions on Computers, 1988.
- Martin Rinard and Pedro Diniz, *Commutativity analysis: a new analysis technique for
  parallelizing compilers*, ACM TOPLAS, 1997.
- Austin Clements et al., *The scalable commutativity rule*, SOSP 2013. Commutativity as seen
  through an interface, checked for POSIX.

psync's resource specifications are commutativity specifications for services, and
`verify/World.lean` proves its schedules correct relative to one.

## Futures and async

*How do you write "start this now, use the result later"?* A **future** is a placeholder for a
value still being computed. The question since the 1970s has been how to get the parallelism of
futures without giving up the readability of sequential code.

Start with:
- Robert Halstead, *Multilisp: a language for concurrent symbolic computation*, ACM TOPLAS,
  1985. `future` as a language construct.
- Barbara Liskov and Liuba Shrira, *Promises: linguistic support for efficient asynchronous
  procedure calls in distributed systems*, PLDI 1988.
- Simon Marlow et al., *There is no fork: an abstraction for efficient, concurrent, and concise
  data access*, ICFP 2014 (Haxl). Independent data fetches batched from sequential-looking code.
- Simon Marlow, Simon Peyton Jones, Edward Kmett and Andrey Mokhov, *Desugaring Haskell's
  do-notation into applicative operations*, Haskell Symposium 2016 (ApplicativeDo).

Rust's `async` gives the futures, and `join!` the parallelism, by hand. psync writes the `join!`
for you.

## Speculation and external synchrony

*May work start before it is known to be needed?* Yes, if nothing it does can be seen until it
is. **Thread-level speculation** runs later iterations of a sequential loop early and discards
them on a conflict. **External synchrony** lets a system run ahead of a slow durable or remote
operation, and holds back only what an outside observer could see.

Start with:
- J. Gregory Steffan and Todd Mowry, *The potential for using thread-level data speculation to
  facilitate automatic parallelization*, HPCA 1998.
- Fay Chang and Garth Gibson, *Automatic I/O hint generation through speculative execution*,
  OSDI 1999.
- Edmund Nightingale, Peter Chen and Jason Flinn, *Speculative execution in a distributed file
  system*, SOSP 2005.
- Edmund Nightingale, Kaushik Veeraraghavan, Peter Chen and Jason Flinn, *Rethink the sync*,
  OSDI 2006.

psync speculates reads past an early exit, never writes, and replays exits in program order.
Snapshot regions hold writes back until a moment that is checked.

## Concurrency control and memory models

*How do many clients share one store so that each sees a world it could have seen alone?* For
databases the answer is **serializability**: the result is that of some serial order. For memory
it is **sequential consistency**: the result is that of some interleaving that keeps each
program's order. Both say which reorderings *other* observers may see, and **litmus tests** such
as store buffering are the smallest programs that tell the models apart.

Start with:
- Leslie Lamport, *How to make a multiprocessor computer that correctly executes multiprocess
  programs*, IEEE Transactions on Computers, 1979.
- Dennis Shasha and Marc Snir, *Efficient and correct execution of parallel programs that share
  memory*, ACM TOPLAS, 1988.
- H. T. Kung and John T. Robinson, *On optimistic methods for concurrency control*, ACM TODS,
  1981.
- Hal Berenson et al., *A critique of ANSI SQL isolation levels*, SIGMOD 1995. Snapshot isolation,
  and why it is not serializable.

This is the line psync came to last, and it changed the book. [The shared world](./safety/shared-world.md)
shows that overlapping two reads of one service is observable, and builds optimistic concurrency
control into the macro.

## Effect systems

*What does a call do to the world?* An **effect system** extends types with what an expression
may read, write or allocate, so that a checker can tell which computations are independent.

Start with:
- John Lucassen and David Gifford, *Polymorphic effect systems*, POPL 1988.
- Jean-Pierre Talpin and Pierre Jouvelot, *Polymorphic type, region and effect inference*,
  Journal of Functional Programming, 1992.
- Robert Bocchino et al., *A type and effect system for deterministic parallel Java*, OOPSLA 2009.

Rust has no effect types. psync infers effects instead: from names and resource specifications in
the macro, and from compiled bodies across crates in `cargo psync check`.

## Translation validation

*Can each output of a compiler be checked, instead of proving the compiler?* A validator compares
one input with one output and either accepts the pair with a proof or rejects it. It is far
smaller than the compiler, and can be proved once.

Start with:
- Amir Pnueli, Michael Siegel and Eli Singerman, *Translation validation*, TACAS 1998.
- George Necula, *Translation validation for an optimizing compiler*, PLDI 2000.
- Xavier Leroy, *Formal verification of a realistic compiler*, Communications of the ACM, 2009
  (CompCert).

psync emits a certificate for each rewritten function, and a checker proved sound in Lean
validates it.

## Rewriting client code for I/O

*Can a tool find the waits worth overlapping in ordinary client code, and rewrite it?* This is
psync's own line, and it is young.

Start with:
- Todd Mowry, Angela Demke and Orran Krieger, *Automatic compiler-inserted I/O prefetching for
  out-of-core applications*, OSDI 1996.
- Karthik Ramachandra, Mahendra Chavan, Ravindra Guravannavar and S. Sudarshan, *Program
  transformations for asynchronous and batched query submission*, IEEE TKDE, 2015 (DBridge;
  first at ICDE 2011).
- Alvin Cheung, Samuel Madden and Armando Solar-Lezama, *Sloth: being lazy is a virtue (when
  issuing database queries)*, SIGMOD 2014.
- Ellen Arteca, Frank Tip and Max Schäfer, *Enabling additional parallelism in asynchronous
  JavaScript applications*, ECOOP 2021 (ReSynchronizer).

[What is new, and what is not](./novelty.md) compares psync with each, measured where it could
be.

## How to follow a line of work

Every chapter ends with a section called *Where to start reading*, with two to four papers. Each
is a door, not a destination. To go through it:

1. **Find the question.** Read the abstract and the introduction, and write down, in one
   sentence, the question the paper answers and for which observer. If you can't, read the
   evaluation, which shows what the authors thought had to be demonstrated.
2. **Go backward.** The related-work section lists what the authors thought they were improving
   on. Pick the one or two papers they compare against in their evaluation, not the ones they
   cite in passing, and repeat step 1 on those. Stop when the question stops changing.
3. **Go forward.** Look the paper up in a citation index (Google Scholar's *Cited by*, Semantic
   Scholar, or the ACM Digital Library) and filter the citing papers by a word from your
   question: *fence*, *litmus*, *speculation*, *async*. Recent papers that cite two of the
   chapter's starting points are usually the frontier.
4. **Check the claim, not the summary.** Survey sections compress. Before relying on what one
   paper says another does, open the other one.

That is how this book's novelty claims were checked, and the method is the same for any line.

## What you can now decide yourself

- Which line of work a question about psync belongs to: find its observer in the map.
- Where to start reading on it: the papers under that line, then forward and backward by the
  method above.
- Whether a claim of novelty holds: check it against the line's own papers, not a survey.

## Where to start reading

If you read only three papers before the rest of this book, read Ferrante, Ottenstein and Warren
(1987) for dependence, Lamport (1979) for what other observers may see, and Marlow et al. (2014)
for overlapping waits in code that still reads sequentially. Between them they hold most of the
questions this book answers for Rust.
