# The shared world: other clients

You have a counter in a key-value store, and a function that increments it:

```rust,ignore
async fn increment(kv: &Store, key: &str) -> Result<u64, Error> {
    let n = kv.get(key).await?.unwrap_or(0);
    kv.put(key, n + 1).await?;
    Ok(n + 1)
}
```

It is correct as long as yours is the only program using the store. This chapter is about the
day it is not. It builds up, one step at a time, what psync owes the *other* programs that share
a service with yours, shows that overlapping calls can break that promise even when the calls
look independent, measures how much of psync's speedup depends on this, and gives the three ways
psync offers to stop depending on it. Everything else in the Safety part assumes this chapter.

## Definitions

- A **client** is any program that sends requests to a service. Your function is one; there may
  be others you never see.
- A client's **program order** is the order in which its code makes its calls.
- An **interleaving** of several clients is one sequence of all their calls in which each
  client's calls keep their program order. The store applies calls one at a time, so every run of
  the clients together is some interleaving. (This is what *linearizable* means for the store.)
- An **outcome** is what every client read.
- A rewrite of your function **refines** the original when every outcome it allows is also
  allowed by some interleaving of the original with the other clients. That is the promise psync
  owes. It does not owe "the same result as when you were alone": with other clients, even the
  original has many possible results.

## One client

Alone, `increment` reads the counter and writes it back, and nothing can come between. Reorder
anything that does not depend on anything else, and nobody can tell: there is nobody else to
look. Most of this book is about this case, and in this case psync's guarantees are proved
([What psync guarantees about the outside world](./world.md)).

## Two clients

Now a second client runs the same `increment` on the same key, at the same time. Even run as
written, without psync, the two can interleave like this:

```text
  client 1: get k -> 0                    put k = 1
  client 2:              get k -> 0                  put k = 1
```

Both read 0, both write 1, and one increment is lost. That is not psync's fault. It is the
original program's, and psync's rewrite allows no outcome the original did not. (Finding code
like this is what *feral concurrency control* studies; see the reading at the end.)

What psync must not do is add outcomes. And here is the surprise: it can, by overlapping calls
that touch *different* keys.

## Store buffering

Two clients, two keys, `A` and `B`, both 0 at the start:

```text
  client 1 (yours):  put A = 1;  get B
  client 2:          put B = 1;  get A
```

Run as written, some client always sees the other's write. Whichever `put` comes first in the
interleaving, the *other* client's `get` comes after it. So "both read 0" is impossible.

To psync, `put A` and `get B` are independent: different keys. So it may overlap them, and the
`get B` may finish first. Now this interleaving is possible:

```text
  client 1:  get B -> 0                       put A = 1
  client 2:              put B = 1;  get A -> 0
```

Both read 0. No interleaving of the programs as written produces that, so the rewrite does not
refine the original. Processor designers know this shape as **store buffering**: it is what a
write buffer does to the classic Dekker mutual-exclusion algorithm.

## Load buffering and message passing

The other two orders are observable too:

| shape | client 1 (yours) | client 2 | possible only if client 1's calls overlap |
|---|---|---|---|
| store buffering | `put A; get B` | `put B; get A` | both read 0 |
| load buffering | `get B; put A` | `get A; put B` | both read 1 |
| message passing | `get A; get B` | `put B; put A` | client 1 sees A = 1 and B = 0 |

The third row is the one to remember: **two reads**. Client 2 writes B, then A, as a producer
publishes data, then a flag. As written, a reader that sees the flag (A = 1) then sees the data
(B = 1). With its reads overlapped, it can see the flag and miss the data.

`verify/Shared.lean` proves all three rows. Each pair of theorems says that no interleaving of
the programs as written produces the outcome, and that some interleaving with client 1's calls
overlapped does (`sequential_sees_a_write` and `overlapped_both_old`, `lb_sequential` and
`lb_overlapped`, `mp_sequential` and `mp_overlapped`; by `decide`, no axioms).

So "independent calls on different keys" is a fact about your function, not about the world.
Overlapping them refines the original only if no other client depends on their order. The
book calls this premise **P11a**.

## How much of psync rests on P11a

Nearly all of its speedup. Counting the functions whose overlaps touch a service at all
(`research/shared-world/shapes.py`):

| | functions | overlapping calls on one service |
|---|---|---|
| graph_suite, the 16 real-world shapes | 11 | 11 |
| the audit's confirmed findings | 40 | 38 |

Most pairs are message passing: two reads of one service (21 pairs in graph_suite, 31 in the
audit). None is store buffering. psync's main use, firing off several reads of one API at once,
is exactly the shape that P11a covers.

## Three ways to stop relying on it

**Say it.** psync reports every place it relies on P11a. A region or loop that runs calls on one
service at once, with no check, gets a line in its report:

```text
  region 0:
    n0: x = get()? [await] {read `kv` `a` (get)}
    n1: y = get()? [await] {read `kv` `b` (get)}
    level 0: n0 || n1
    relies on P11a for `kv`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
```

Calls on unnamed services, such as free functions declared `calls = read`, count too. psync can't
tell which service they reach, so it counts their pairs instead: "relies on P11a for unnamed
services (3 pair(s))". `cargo psync check --notes` shows the same thing as a note on the
function.

**Keep the order.** `#[psync::graph(consistency = strict)]` keeps the order of every call on a
service or server in that function, including calls declared `independent`. Calls on files and
local state still overlap. On the measured examples this removes nearly all of psync's speedup,
for the reason in the table above. And `consistency = "strict"` at the top of a crate's
`psync.toml` turns every remaining reliance into an error in `cargo psync check`, so the check
fails until each function is strict, uses a snapshot, or is changed. It also refuses the file
premise `files = "distinct"` ([Two spellings, one file](./check.md#two-spellings-one-file)):
under strict, differently spelled paths that no gate compares conflict again.

**Check it.** Where the service keeps versions, psync can keep the overlap and check, at one
moment, that no other client came between. That is the next section.

## Checking it: snapshot regions

Write the function against `psync::snapshot::Kv` and ask for a snapshot:

```rust,ignore
#[psync::graph(snapshot(kv))]
async fn increment(kv: &Etcd, key: &String) -> std::io::Result<u64> {
    let n = kv.get(key).await?.unwrap_or(0);
    kv.put(key.clone(), n + 1).await?;
    Ok(n + 1)
}
```

Three more definitions:

- A key's **revision** is a number the store changes on every write to that key. etcd calls it
  `mod_revision`; Kubernetes, `resourceVersion`; HTTP, the ETag.
- The **buffer** holds the region's writes until the end. The region's later reads of a key it
  wrote see the buffered value (*read your own writes*).
- The **moment** is one conditional write at the end of the region. It commits the buffer only if
  every key the region read still has the revision it was read at, checked and applied in one
  atomic step. With etcd, it is one `Txn` whose compares are the read keys' `mod_revision`s.

The body runs against the snapshot, rewritten as usual, so its reads may overlap. If the moment
fails, another client wrote something the body read. Then nothing has been written, and psync
runs the body again as written, against the real store.

Why this refines the original: if the moment succeeds, every key the region read had, at the
moment, the value it was read at. So the region read exactly what it would have read had it run
*all at once, at the moment*. And all at once is one interleaving of the original with every other
client. `verify/Snapshot.lean` proves it (`guarded_refines`, propext only). The core lemma,
`exec_agree`, says that two stores that agree on every key the region reads give the same run.
`unguarded_loses_update` shows the check is needed: without it, the increment overwrites another
client's write.

A read-only region is checked too. Its moment writes nothing, but still compares every read
key's revision, so the message-passing outcome is refused, and the body runs again.

`tests/etcd.rs` runs this against a real etcd (3.5.33):

- unguarded, a concurrent write is lost;
- guarded, the commit is refused, and the replay sees the other write;
- a read-only region, with another client writing between its two reads, is refused once and
  never returns the new A with the old B. Remove the check on empty commits and the test fails.

The rules:

- The body may call only `kv`, because a failed moment runs it again. Anything else is a compile
  error that names the effect.
- The function returns a `Result` whose error converts from the store's error. A moment whose
  outcome is unknown, such as a dropped connection, is returned as that error and not replayed.
- The service must change a key's revision on every write to it, and check and commit in one
  atomic step. etcd, DynamoDB (`TransactWriteItems` with `ConditionCheck`) and a serializable
  Postgres transaction can. Plain HTTP and S3 `If-Match` condition only the object being written,
  so there the order stays an assumption, and the report says so.

*A construal* (it does work here, but it is ours, not the grammarians'). Pāṇini's
*Aṣṭādhyāyī* has the same problem: some 4,000 rules act on one shared form, and he must say which
rule sees which result. Rule 6.4.22, *asiddhavad atrābhāt*, makes the rules of one domain all
apply to the same input, blind to each other's output, as a snapshot does. Rule 8.2.1,
*pūrvatrāsiddham*, decides visibility by the rules' order, not by when they happen to apply. The
moment is the second idea made checkable: the region's reads count as taken at one point in the
order of the store's writes, and the revision check is how a client can know that they were.

## Prior work and novelty

| Work | What it does | How psync differs |
|---|---|---|
| Delay sets (Shasha and Snir, 1988) | Which reorderings of a parallel program's memory accesses another processor can observe; the store-buffering cycle | The same question asked of a client's calls on a service. psync's answer is to report, order or check, rather than insert fences |
| Optimistic concurrency control (Kung and Robinson, 1981) | Read, validate the read set at commit, restart on conflict | Snapshot regions are OCC with backward validation. What is new is that a compiler derives them from ordinary sequential client code |
| Thread-level speculation and Block-STM (Steffan and Mowry, 1998; Gelashvili et al., 2023) | Run sequential code concurrently, validate, re-execute, prove the result equals the sequential order | In one address space. psync's validation is against an external service's own clock |
| DBridge and Sloth (Chavan et al., 2011; Cheung et al., 2014) | Rewrite database clients automatically into batched or asynchronous queries | They assume the database's isolation. psync states the premise, and checks it where it can |
| Feral concurrency control, ACIDRain (Bailis et al., 2015; Warszawski and Bailis, 2017) | Find application code that silently assumes isolation | Detection. psync reports its own reliance, and removes it under a snapshot |

## Exercises

1. Your function reads `config` and then `feature_flags` from one Redis, and nothing else. Which
   row of the litmus table can another client make visible if psync overlaps the two reads?
2. The same function, under `snapshot(redis)`. What does Redis need for this to be sound, and
   which Redis feature gives it?
3. Why does pinning *all* of a region's reads to its start, with each write conditioned only on
   its own key, not prevent store buffering?
4. A snapshot region's body writes a log line before it calls `kv.put`. What does psync do, and
   why?

<details>
<summary>Answers</summary>

1. Message passing. A writer that updates `feature_flags`, then `config`, may be seen with the
   new `config` and the old flags.
2. A per-key revision that changes on every write, and a check-and-commit over several keys in one
   atomic step. In Redis that is `WATCH` on the keys read, then `MULTI`/`EXEC` for the writes.
   psync's `Versioned` trait would need an implementation for it; today `tests/etcd.rs` is the
   only one.
3. In store buffering, client 2 writes `B`, which client 1 read but does not write. A condition
   on `A`, the key client 1 writes, passes. Reading earlier only makes the stale read more
   likely. The moment has to validate every key read, which is why it needs a multi-key
   condition.
4. It refuses to compile the function. A failed moment runs the body again, so the log line would
   be written twice. The compile error names the effect.

</details>

## What you can now decide yourself

- Whether an overlap psync made can be seen by another client: does any other program write a
  key this function reads, and depend on the order of the function's calls?
- Which of the three answers fits a service: report and accept, keep the order, or check under a
  snapshot. The answer depends on whether the service keeps per-key revisions with a multi-key
  conditional write.
- Whether a "relies on P11a" line in a report matters. It matters when the service is shared and
  its writers publish in an order that readers depend on.

## Where to start reading

- Leslie Lamport, *How to make a multiprocessor computer that correctly executes multiprocess
  programs*, IEEE Transactions on Computers, 1979. It defines sequential consistency: the result
  of any run is that of *some* interleaving that keeps each program's order. That is the
  refinement this chapter asks for.
- Dennis Shasha and Marc Snir, *Efficient and correct execution of parallel programs that share
  memory*, ACM TOPLAS, 1988. Which reorderings are observable, found as cycles between programs.
  Store buffering is the smallest.
- H. T. Kung and John T. Robinson, *On optimistic methods for concurrency control*, ACM TODS,
  1981. Read, validate and write phases, which snapshot regions reproduce.
- Peter Bailis et al., *Feral concurrency control: an empirical investigation of modern
  application integrity*, SIGMOD 2015. How real applications assume isolation without saying so.

To follow the line backward, start from Shasha and Snir's references, which lead to Lamport and to
the database work on serializability (Eswaran, Gray, Lorie and Traiger, *The notions of
consistency and predicate locks in a database system*, CACM 1976). To follow it forward, look up
the papers that cite Shasha and Snir and mention *fence insertion* or *litmus tests*. Alglave,
Maranget and Tautschnig, *Herding cats* (TOPLAS 2014), is the hub there. Those that cite Kung and
Robinson and mention *deterministic* or *Block-STM* lead to speculative execution of sequential
code. [The literature, mapped](../literature.md) places this line among the others.
