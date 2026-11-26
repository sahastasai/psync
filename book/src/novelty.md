# What is new, and what is not

psync stands on a lot of earlier work. This chapter says, idea by idea, who did it first, what
psync does differently, and where its speedups come from. Every chapter that introduces one of
these ideas ends with a short *Prior work and novelty* section that goes into more detail.

Each source below was read from the paper or the official documentation (the research notes, with
a quote and section for each, are in the repository at `research/prior-work-verified.md`). Where a
source could not be read, this chapter says so rather than guess.

## The short version

Almost every *single* idea in psync has been done before, often decades ago:

- **Overlapping independent awaits automatically.** ReSynchronizer did it for JavaScript in 2021,
  with a side-effect analysis and a table of file-system and network calls.
- **Joining independent chains at compile time.** GHC's ApplicativeDo does it for Haskell.
- **Raising failures in their sequential order.** Haxl and Safe Futures both do it.
- **Prefetching I/O in loops.** Compilers have done it since 1996.
- **Proving that a concurrent schedule equals the serial one.** Safe Futures proves it.
- **Cross-crate summaries over MIR.** These exist for memory-safety analysis.
- **Predicting a speedup from a dependency graph.** WebProphet does it for web pages.

What psync adds is the **combination**, and a few specific differences in each idea that the
earlier systems do not have:

1. **Effects compared by target, not by kind.** ReSynchronizer keeps every file read behind every
   file write. psync compares paths, URLs and keys, so two writes to different files overlap. When
   the targets are only known at run time, a **gate** compares the values, file identity included,
   and falls back to the original order when they collide. The closest precursor, Quasi-Static
   Scheduling for Safe Futures, places barriers by static alias analysis, for memory only.
2. **Rust's control flow.** `?`, `return`, `break` and `continue` inside chains, and loops turned
   into bounded prefetch. ReSynchronizer never moves code across a `return` or a loop test;
   ApplicativeDo never reorders effects at all.
3. **No new runtime, no threads, no annotations.** The rewrite is one future that polls its chains
   on the caller's task. It works on Tokio, embassy or a microcontroller, with borrowed data.
   Haxl needs its own monad, Safe Futures a modified JVM, Æminium a new language, DPJ annotations.
4. **A certificate per function, checked by a proven-sound checker, against a model of the outside
   world.** Translation validation (Pnueli, Necula) checks a compiler's output once per run; Safe
   Futures proves schedules equivalent for memory. psync's Lean checker validates each rewritten
   function's schedule, with I/O events allowed to reorder only where a commutativity
   specification of the service says they commute.

## Idea by idea

| Idea | Closest prior work | What it already did | What psync does differently | More |
|---|---|---|---|---|
| Overlap independent awaits | ReSynchronizer (ECOOP 2021), AutoFutures (2012) | automatic await overlap in JavaScript, with a file/network effect table; futures for independent Java calls | Rust, at compile time, in a macro; effects by target; exits and loops; gates and certificates | [Basic concepts](./guide/concepts.md#prior-work-and-novelty) |
| Chains joined in levels | ApplicativeDo (Haskell 2016), Haxl (ICFP 2014) | independent segments joined concurrently, decided from bindings | reorders past statements whose *effects* are independent, not only their bindings | [Basic concepts](./guide/concepts.md#prior-work-and-novelty) |
| Early exits | Haxl §8.1, Safe Futures (OOPSLA 2005) | the leftmost exception wins, so the result is deterministic | Rust `?`, `return`, `break`, `continue`, across chains on one task | [Early exits](./guide/exits.md#prior-work-and-novelty) |
| Loops | Mowry et al. (OSDI 1996), `futures::StreamExt::buffered` | compiler-inserted I/O prefetch hints; hand-written bounded concurrency | runs the real calls early, so it checks items for conflicts | [Loops](./guide/loops.md#prior-work-and-novelty) |
| Effects of the outside world | ReSynchronizer Table 1, DPJ (OOPSLA 2009), QSS (PPoPP 2008) | effect tables per environment; nested regions; barriers from alias analysis | targets that overlap by prefix, value gates with file identity | [Side effects](./safety/effects.md#prior-work-and-novelty) |
| Summaries across crates | Zhou, Sun and Criswell (2023), MirChecker (CCS 2021) | per-function MIR summaries for whole programs | the summaries hold effects and their targets, fed back to the macro | [From MIR to summaries](./internals/compiler.md#prior-work-and-novelty) |
| Certificates | Translation validation (1998, 2000), CompCert, Safe Futures | per-run validation; a verified compiler with identical I/O traces; serial equivalence for memory | I/O may reorder under a commutativity spec; a Lean checker proved sound | [Certified schedules](./safety/certificates.md#prior-work-and-novelty) |
| World model | Scalable Commutativity Rule (SOSP 2013), linearizability (1990) | interface-level commutativity of POSIX calls; atomic operations | the same idea, used to justify reordering a client's calls | [The outside world](./safety/world.md#prior-work-and-novelty) |
| Predicting the speedup | Coz (SOSP 2015), Yang and Miller (1988), WebProphet (NSDI 2010) | virtual speedups; critical paths; what-if latency from a fetch graph | the graph comes from the code, per control path, for one automatic rewrite | [Predicting the speedup](./guide/predicting.md#prior-work-and-novelty) |
| Synchronous code (Phase II) | thread-level speculation (ISCA 2000), SpecHint (OSDI 1999), Rayon | speculative threads that stall on system calls; speculative read hints; data parallelism by hand | real calls, reads and ordered writes, on worker threads, chosen automatically | [Phase II design](./phase2/design.md#prior-work-and-novelty) |

## Where the speedup comes from

psync does no work faster. It *waits* less. When a function makes several calls that wait on the
network or the disk, the sequential code waits for each in turn: the sum of the waits. After the
rewrite, each level waits as long as its slowest chain. So the speedup is roughly

```text
speedup ≈ (sum of all waits) / (sum over levels of the longest chain in each level)
```

and psync can compute that number before it rewrites anything
([Predicting the speedup](./guide/predicting.md)). This is why the speedups below are 1.6× to 6.9×.
Three waits of equal length give 3×; a loop of six items with a bound of 16 gives 6×; a function
whose second half must wait for its first gains little.

{{#include figures/graph-suite.svg}}

The other systems in the table get their speedups from the same place; none of them reports
results on these Rust shapes, so the figure has no comparison bar. What psync's differences buy is
*coverage*: the share of real functions it may rewrite at all. Nine of the sixteen shapes above
are loops (P2 and P3), and ReSynchronizer only moves statements within one block, never across a
loop test (its §4.6). Those nine, with speedups of 3.1× to 6.9×, are the part of the figure that
needs psync's loop rewriting. Comparing the tools on the same code, by measurement, is still to do.

## What psync does not claim

- **It is not sound on its own.** It assumes that names mean what they say (`get` reads, `put`
  writes), that unknown calls only read, and that different receivers are different resources
  ([What is checked, what is assumed](./internals/soundness.md)). A certificate proves a schedule
  safe *given* the effects psync found, not that it found the right ones; the proof that summaries
  over-approximate real accesses covers a fragment of MIR ([Certified schedules](./safety/certificates.md)).
- **It does not batch or cache.** Haxl, Stitch and DataLoader merge many small reads into one
  request. psync sends the same requests, at the same time.
- **It can hurt under load.** Offering every request at once can overload a server: 32 clients
  refreshing DataFusion's catalog together ran at 0.76× ([kube-rs and DataFusion](./case-studies/kube-datafusion.md)).

{{#include figures/under-load.svg}}

## Sources

- Arteca, Tip, Schäfer. *Enabling Additional Parallelism in Asynchronous JavaScript Applications* (ReSynchronizer). ECOOP 2021.
- Marlow, Brandy, Coens, Purdy. *There is No Fork* (Haxl). ICFP 2014.
- Marlow, Peyton Jones, Kmett, Mokhov. *Desugaring Haskell's do-notation into Applicative Operations* (ApplicativeDo). Haskell Symposium 2016.
- Molitorisz, Schimmel, Otto. *Automatic Parallelization using AutoFutures*. KIT, 2012 (extended abstract).
- Stork et al. *Æminium: A Permission-Based Concurrent-by-Default Programming Language Approach*. TOPLAS 2014.
- Bocchino et al. *A Type and Effect System for Deterministic Parallel Java*. OOPSLA 2009.
- Welc, Jagannathan, Hosking. *Safe Futures for Java*. OOPSLA 2005.
- Navabi, Zhang, Jagannathan. *Quasi-Static Scheduling for Safe Futures*. PPoPP 2008.
- Rinard, Diniz. *Commutativity Analysis*. TOPLAS 1997.
- Clements et al. *The Scalable Commutativity Rule*. SOSP 2013.
- Herlihy, Wing. *Linearizability*. TOPLAS 1990.
- Li et al. *MirChecker*. CCS 2021. Zhou, Sun, Criswell. *Fast Summary-based Whole-program Analysis to Identify Unsafe Memory Accesses in Rust*. arXiv 2310.10298, 2023.
- Ho et al. *Charon*. arXiv 2410.18042. Ho, Protzenko. *Aeneas*. ICFP 2022.
- Pnueli, Siegel, Singerman. *Translation Validation*. TACAS 1998. Necula. *Translation Validation for an Optimizing Compiler*. PLDI 2000.
- Leroy. *Formal Verification of a Realistic Compiler*. CACM 2009. Bell. *A Proof Theory for Loop-Parallelizing Transformations*. Princeton, 2014.
- Mowry, Demke, Krieger. *Automatic Compiler-Inserted I/O Prefetching for Out-of-Core Applications*. OSDI 1996.
- Curtsinger, Berger. *Coz*. SOSP 2015. Yang, Miller. *Critical Path Analysis for the Execution of Parallel and Distributed Programs*. ICDCS 1988. Zhou et al. *wPerf*. OSDI 2018. Li et al. *WebProphet*. NSDI 2010.
- Steffan et al. *A Scalable Approach to Thread-Level Speculation*. ISCA 2000. Chang, Gibson. *Automatic I/O Hint Generation through Speculative Execution* (SpecHint). OSDI 1999.

Not read, so not relied on: Kremlin (PLDI 2011), which reportedly predicts parallel speedup and
must be checked before psync claims its predictor is new; Hollingsworth and Miller's *slack*; the
Asynchronizer tools for Android and C#; Rudra's paper.
