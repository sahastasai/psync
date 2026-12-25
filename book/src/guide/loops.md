# Loops

The most common missed concurrency in real code is an await inside a loop. In the audit behind psync,
it was 99 of 193 findings:

```rust,ignore
for key in keys {
    let meta = store.head(key).await?;   // one round trip per key, one at a time
    total += meta.size;
}
```

psync rewrites `for` loops so that the awaited work at the front of each iteration runs *ahead*,
up to `bound` iterations at a time. The rest of each body still runs in order.

## Run it first

The guide's running example is `profile_page` from [Project: concurrency by hand](../by-hand.md),
grown one chapter at a time in
[`examples/profile.rs`](https://github.com/sahastasai/psync/blob/main/examples/profile.rs). It runs
each function as written (`#[psync::graph(off)]`) and with psync, and checks that both return the
same value. Every API call takes 100 ms. Here, it fetches a name for every friend:

```sh
cargo run --example profile --no-default-features -- loops
```

```text
loops: friend_names(7), four friends
  as written                  501 ms  5 calls
  psync                       200 ms  5 calls
```

```rust,ignore
#[psync::graph(effects(read(user, posts, avatar, friends)))]
async fn friend_names(api: &Api, user_id: u64) -> Result<Vec<String>, Error> {
    let friends = api.friends(user_id).await?;
    let mut names = Vec::new();
    for id in friends {
        let friend = api.user(id).await?;
        names.push(friend.name);
    }
    Ok(names)
}
```

As written, the four `api.user` calls run one after another. psync runs them together, then
pushes the names in order, so `names` is the same list. The rest of this chapter explains when
that is allowed.

The graph psync built for it, drawn from its report. The loop is one node of the function's region; below, how psync runs its items:

{{#include ../figures/graph-friend_names.svg}}

## Definitions

- An **iteration** is one run of the loop body, for one **item** of what the loop iterates over.
  Rust runs iterations one after another: the next starts when the last has ended.
- **Loop-carried state** is anything one iteration writes and a later one reads: a running total,
  a set of keys already seen.
- The **prefix** is the body's leading awaited statements. psync may **prefetch** it: run it for
  later items while earlier items are still being handled, at most `bound` at a time.
- A **guard** is an `if` around awaited work in the body. That work runs ahead only for the items
  that pass it.
- **Fission** splits one loop into two over the same items: first the statements that update
  loop-carried state, then the rest, which can then be prefetched.

The promise is the one from [Basic concepts](./concepts.md): each item's body sees the values it
would have seen, and the statements after the prefix run in item order.

## Why the overlap preserves the loop

Think of the loop as a fold: start with state `s₀`, run `body` for item 0 to get `s₁`, then run it
for item 1 to get `s₂`, and continue. Prefetching overlaps only the prefix computations. For each
item, it must still use the value that the sequential fold would have supplied when that prefix is
used. In the pure value-buffer model, a rest must not write a location a later prefix reads, for
every earlier/later pair. In the operation model, independence also excludes shared writes and
conflicts in the other direction, and prefixes must be pairwise independent. The theorem `prefetch_correct` in `verify/Loops.lean` shows that every
allowed interleaving has the sequential result under those premises; `prefetch_needs_independence`
is a counterexample when the premise is removed. The full list of statements and their premises is
in [the internals proof map](../internals/loops.md#the-proof-map).

For example, with two items, the sequential order is `prefix(0), rest(0), prefix(1), rest(1)`.
The prefetched order may be `prefix(0), prefix(1), rest(0), rest(1)`. If `rest(0)` writes a value
that `prefix(1)` reads, the latter order can give item 1 an old value. If those locations are
independent in this fuller sense, moving `prefix(1)` earlier preserves the state. This is the small
induction step behind the fold argument: after each rest, the next prefix's saved reads still
match the state at their sequential point of use.

This argument is about the bounded Lean schedule model and its stated footprints. It does not by
itself prove that Rust code has those footprints or that generated code follows the model. The remaining assumptions and available
certificate and code-link checks are described in [What we proved](../safety/proved.md#how-we-know-they-are-right)
for those separate links. Exits need an additional condition: a later speculative prefix may
not change live state when an earlier item exits; see `prefetch_exits` and its counterexample in
that same theorem map. At the final item, the generated schedule must also avoid reading item `n`
when the loop has only `n` items; `issue_correct` in `verify/LoopPipeIssue.lean` proves that guarded
depth-one case.

## Prefetching

```rust,ignore
#[psync::graph(bound = 8)]
async fn sizes(store: &Store, keys: &[String]) -> Result<u64, Error> {
    let mut total = 0;
    for key in keys {
        let meta = store.head(key).await?;
        total += meta.size;
    }
    Ok(total)
}
```

```text
  loop `for key in keys`: prefetch [meta = head()?], 8 at a time
```

The leading awaited statements of the body are its **prefix**. Here that is
`let meta = store.head(key).await?`. psync turns the prefix into an async closure, runs it for
every item with at most 8 in flight, and then runs the rest of the body for each item, in order.
This is the real generated code, shortened:

```rust,ignore
let __psync_iter = keys;
let __psync_each = ::psync::__private::over_at::<2, true, false, false, _, _, _>(&__psync_iter, async |key| {
    // the prefix, with `?` recorded instead of taken
    let meta = match Branch::branch(store.head(key).await) { Ok(v) => v, Err(r) => { /* record r */ } };
    Some((meta,))
});
let __psync_futures: Vec<_> = __psync_iter.into_iter().map(|item| __psync_each(item)).collect();
let __psync_items = ::psync::__private::join_all_bounded(__psync_futures.into_iter(), 8usize).await;
for (__psync_e, __psync_out) in __psync_items {
    if let Some(r) = __psync_e { Rethrow::rethrow(r)?; }   // the first failing key, in order
    let (meta,) = __psync_out.unwrap();
    total += meta.size;
}
```

Three things to know about this shape:

- **`bound` limits how many prefixes are in flight, not how far ahead they run.** Each item's
  prefix starts as soon as a slot frees. All prefixes complete before the rest of the body runs for
  the first item, unless the loop streams its rests (below).
- **Errors are replayed in order.** If key 3 and key 7 both fail, the function returns key 3's
  error, as the sequential loop would. But keys 4 to 7 (and every later key) were still looked up.
  That is the speculation the attribute allows. For reads it does not matter. For writes, see
  [Side effects](../safety/effects.md).
- **All results are buffered.** The loop holds every item's prefix output (and creates every
  item's future up front) until the rest of the body runs. `bound` does not reduce this. For very
  long loops over large results, batch the input yourself
  ([Memory](./patterns.md#memory)).

`bound` defaults to 16. You set it per function: `#[psync::graph(bound = 4)]`.

### Streamed rests: `#[psync::stream]`

Because every prefix completes before the first rest, a loop takes its I/O time *plus* its CPU
time. Take a loop that queries each table and then decodes the rows: all the queries run first,
then all the decoding. `#[psync::stream]` on the loop runs each item's rest as soon as that item's
prefix, and every earlier one, has finished, while later prefixes are still pending. The loop then
takes about the longer of the two.

```rust,ignore
#[psync::stream]
for t in tables {
    let rows = db.read_rows(&t).await;   // the prefix: later tables' queries keep running
    total += decode(&rows);              // the rest: runs as soon as this table's rows are in
}
```

- **The rests stay in item order**, each after its own prefix. That order lies between the
  sequential loop's and the prefixes-first one, and is proved to give the loop as written under
  the same conditions as prefetching (`streamed_correct` in
  [What we proved](../safety/proved.md)).
- **psync streams only a loop whose prefix writes nothing and whose rest does not await.** When a
  rest ends the loop (`?`, `return`, `break`) or panics, the prefixes still running are dropped,
  which undoes nothing sequential code did only because they only read. A rest that awaits would
  stop the remaining prefixes from being polled. `explain` says `rests streamed`, or
  `rests not streamed:` and why.
- **It is a hint, not the default,** because the prefixes' futures stay alive while the rests
  run: the borrow checker may reject a loop whose prefixes borrow what its rest changes, where
  the prefixes-first loop compiled.
- **Certified by the same check.** A streamed loop's certificate is the one a prefetched loop
  gets, and `psync-cert` decides it the same way. Its meaning for the streamed order is
  `LoopRegion.agree_streamed` (see [What we proved](../safety/proved.md)), from the same premises.

Measured with 16 tables, `bound = 4`, a timer for each query and a spin for each decode (release
build, `measure` in `tests/streamed.rs`, which is ignored by default; two runs agreed within 2 ms):

| Query | Decode | Prefixes first | Streamed |
|---|---|---|---|
| 10 ms | 10 ms | 202 ms | 172 ms |
| 10 ms | 2 ms | 76 ms | 50 ms |
| 2 ms | 10 ms | 170 ms | 163 ms |
| 20 ms | 5 ms | 162 ms | 103 ms |

Prefixes first takes the four waves of queries plus every decode (40 + 160 = 200 ms in the first
row). Streamed takes about the first query plus every decode (10 + 160 = 170 ms). It gains most
when the queries and the decoding take similar time, and little when decoding dominates. While a
rest runs, the queries already in flight go on, but a new one starts only at the next poll, so
streamed stays a little above the ideal (50 ms against 42 ms in the second row).

The tests are in `tests/streamed.rs`, and `tests/trace.rs` (`a_streamed_loop_is_compared`) checks
the run against the plan.

### Rests on threads: `#[psync::par]` on a streamed loop

A streamed loop still runs its rests one at a time on the task that polls it. When decoding
dominates, that is most of the loop's time. `#[psync::par]` next to `#[psync::stream]` runs the
rests that are ready in one poll together: the first on the polling thread, the others on the
pool (the one [Synchronous code](../phase2/using.md) uses).

```rust,ignore
#[psync::stream]
#[psync::par]
for t in tables {
    let rows = db.read_rows(&t).await;                              // the prefix
    std::fs::write(to.join(format!("{t}.yaml")), render(&rows))     // the rest: its own file
        .unwrap();
}
```

- **The rests of two items must not meet,** besides the conditions of streaming. psync runs a
  loop's rests on threads only if:
  - nothing a rest writes outlives its item (not `total += …`, not `out.push(…)`);
  - no rest writes the same target for every item;
  - its rest cannot end the loop (`?`, `return`, `break`, `continue`), because it runs in a closure;
  - its prefix cannot exit.

  Otherwise `explain` says `rests streamed, not on threads:` and why, and the rests stay
  streamed on one thread. `explain` says `rests streamed, on threads` when they run on threads.
- **Targets an item names are compared at run time,** as for a prefix: two items naming the same
  file run the loop as written.
- **The compiler checks the rest too.** One closure runs every item's rest, so a rest that changes
  a local it captures does not compile, and what it shares must be `Sync`.
- **Panics:** each rest's panic is caught. The first, in item order, is resumed after every rest
  of its batch has finished. A prefix's panic is resumed after the rests of the items before it.
- **Proved and certified:** `ParLoopRegion.agree_par` (see [What we proved](../safety/proved.md))
  gives the loop as written when the rests of two items are independent, `rr`. `psync-cert` then
  checks `rr` on top of the loop check (`checkParRests`).

Measured as above, against streamed rests on one thread (release build, `measure` in
`tests/par_rests.rs`, which is ignored by default; two runs):

| Query | Decode | Streamed | On threads |
|---|---|---|---|
| 10 ms | 10 ms | 171 ms | 61–91 ms |
| 10 ms | 2 ms | 49 ms | 45–46 ms |
| 2 ms | 10 ms | 163 ms | 48–53 ms |
| 20 ms | 5 ms | 101 ms | 91 ms |

It gains most when decoding dominates, and little when the queries do: then the loop already
takes about its I/O time.

## When a loop stays sequential

A prefix may only touch per-iteration data. That means the loop pattern and anything bound inside
the body. If it reads something an earlier iteration writes, the iterations depend on each other:

```rust,ignore
for item in items {
    let next = combine(total, item).await;    // reads `total`, which the previous iteration wrote
    total = next;
}
```

```text
  loop `for item in items`: reads `total`, which the loop body writes
```

The prefix may not have outside effects that later iterations would see either. A prefix that
writes the same file or service in every iteration, or writes anything at all when an earlier item
might end the loop, stays in order.

The reasons a loop is left alone are:

| Reason | Meaning |
|---|---|
| ``writes `x`, which outlives the iteration`` | the prefix writes loop-carried state |
| ``reads `x`, which the loop body writes`` | the prefix reads loop-carried state |
| `would <effect> in every iteration at once` | the prefix writes a file or service whose target does not depend on the item, so every iteration would write the same thing |
| `<effect> vs <effect>, which every iteration performs` | the prefix's effect conflicts with one the rest of the body has |
| `would <effect> for later items before knowing whether an earlier item ends the loop` | the body can `?`, `return` or `break`, and the prefix writes; `#[psync::speculate]` allows it (see [Fission](#fission-loop-carried-state-first)) |
| `no awaited statement can run ahead` | nothing awaited is left once the above are excluded |
| `` `ref` in the loop pattern `` | `ref` bindings cannot be moved into a closure |

`<effect>` is written as in [`explain`](./explain.md), for example ``write `store` `d` (upload)``.

Read-modify-write caches are a common case:

```rust,ignore
for k in keys {
    if !cache.contains_key(&k) {
        let v = api.get(k).await;
        cache.insert(k, v);
    }
}
```

psync cannot know whether two keys are equal. Two iterations with the same key would do the lookup
twice instead of once. So this loop stays sequential. If you know the keys are distinct, or a
duplicate lookup is fine, say so with [`#[psync::independent]`](./hints.md):

```rust,ignore
#[psync::independent]
for k in keys { /* same body */ }
```

## Guards

Work behind an `if` runs ahead only for the items that reach it:

```rust,ignore
for g in all {
    let key = g * 10;
    if self.mode.is_queryable(g) {
        let versions = self.client.query(g).await?;
        self.groups.push((key, versions));
    }
}
```

The prefix becomes `let __psync_g = if <cond> { Some(<awaited work>) } else { None };`. The rest of
the body unpacks it. Reads and writes are tracked per field, so writing `self.groups` does not
conflict with reading `self.mode` or `self.client`. The test
`guarded_loop_bodies_prefetch_with_field_sensitivity` checks this shape. It is kube-rs's discovery
loop.

An **early-exit guard** works too. Here a pure condition comes first and leaves the iteration:

```rust,ignore
for split in splits {
    if split == 0 {
        continue;
    }
    let m = api.search(split).await?;
    out.push(m);
}
```

```text
  loop `for split in splits`: prefetch [__psync_g2 = search()], 16 at a time
```

psync inverts the guard: the prefix is `if split == 0 { None } else { Some(search) }`. So no
search runs for an item that the guard skips. The `continue` is still performed in place.

## Fission: loop-carried state first

Some loops update shared state before they await: a dedupe set, a map removal, a reservation
counter. The awaited part depends on that state, but only on the current item's share of it.
psync splits the loop in two. First it runs the leading non-awaiting statements for every item. Then
it prefetches the rest:

```rust,ignore
for d in digests {
    if published.insert(d) {                 // carried state: runs first, for every item
        let receipt = store.upload(d).await?;
        uploaded.push(receipt);
    }
}
```

As written, this loop stays sequential, for a reason that has nothing to do with the dedupe set:

```text
  loop `for d in digests`: would write `store` `d` (upload) for later items before knowing whether an earlier item ends the loop (`#[psync::speculate]` allows it)
```

`upload` writes, and its `?` can end the loop. If item 3's upload fails, sequential code never
uploads item 4, but a prefetching loop already has. Here that is harmless: uploads are
content-addressed, so uploading a blob nobody records is a no-op. Say so on the loop:

```rust,ignore
#[psync::speculate]
for d in digests { /* same body */ }
```

```text
  loop `for d in digests`: prefetch [__psync_g8 = upload()], 8 at a time
```

The generated code first builds `[(d, published.insert(d)) for each d]` in a plain loop. Then it
prefetches `upload` for the entries whose flag is true. This is jdx/mise's remote task cache. It is
the `tools-13` shape in `graph_suite`, with the same hint, at about 3.5×.

Exits in the first loop that would end the whole loop are deferred until the items before them are
done. These are `return`, `?`, or a `break` to an outer loop. Sequential code performs them at that
point, too:

```rust,ignore
for table in tables {
    let Some(batch) = pending.remove(&table) else { continue };
    if batch == 0 {
        return Err(Error("empty batch"));    // first loop stops here; items before it are written,
    }                                         // then the error is returned
    written += w.write_batch(batch).await;
}
```

Fission only applies when the two halves do not touch the same carried state. Per-iteration names
flow from the first half to the second.

## Nested loops

A loop whose body is only another loop is treated as one loop over the pairs:

```rust,ignore
for group in &groups {
    for resource in group {
        if *resource == 0 { continue; }
        let items = api.list(*resource).await?;
        listed.push(items);
    }
}
```

```text
  loop `for group in & groups`: prefetch [__psync_g2 = list()], 16 at a time
```

All resources of all groups run ahead together, not just one group's. This only happens when:

- the outer body is exactly the inner loop;
- neither loop is labeled;
- the inner body has no `break`;
- the outer item is a plain binding.

The outer item is paired with every inner item, so it must be `Copy`, for example a reference. If it
is not, the generated code does not compile. It does not silently change meaning.

When the inner loop is not the whole body, the two loops are rewritten separately, and **their
bounds multiply**. An outer loop with bound 16 around an inner loop with bound 8 can have
16 × 8 = 128 requests in flight. [Patterns and pitfalls](./patterns.md) shows what that did to a
single storage server.

## `while` loops

psync cannot reason about a `while` condition from tokens. It cannot tell that the condition is
driven only by the statements before the first await. So `while` loops are rewritten only when you
assert it:

```rust,ignore
#[psync::independent]
while size < min {
    let guard = size as u32;
    size += 1;
    idle.push(connect(guard).await);
}
```

```text
  loop `while size < min`: prefetch [__psync_h4 = connect()], 16 at a time
```

The first half (`guard`, `size += 1`) runs as a plain `while` loop and collects each iteration's
`guard`. The connections are then made concurrently. This is sqlx's `try_min_connections`: reserve
in order, connect concurrently.

## Prior work and novelty

| Work | What it does | How psync differs |
|---|---|---|
| Mowry, Demke, Krieger (OSDI 1996) | A compiler inserts I/O prefetch hints into loops of out-of-core programs. The hints are non-binding, so they can never change the result. | psync runs the *real* call early. That is why it needs per-item checks: two items naming the same file must stay in order. |
| `futures::StreamExt::buffered(n)` and `buffer_unordered(n)` | Run up to `n` futures at once, without threads. | This is the hand-written form of psync's bounded prefetch; psync writes it for you and checks the items' effects. |
| ReSynchronizer (ECOOP 2021) | Does not move statements across a loop test. | Loops are where psync gains most: nine of the sixteen shapes in the [graph suite](../case-studies/graph-suite.md) are loops, at 3.1× to 6.9×. |
| Polyhedral compilers (Polly) and DOALL | Parallelize loops whose iterations are independent, for memory. | psync's loops are independent in their *effects*: requests and files, not array cells. |

## Exercises

Predict the `loop` line of the report, then check with `psync-expand FILE LINE` on a file holding
the function.

1. Add a second lookup to `sizes`, after `meta`: `let tags = store.tags(key).await?;`, and add
   `tags.len() as u64` to `total`. What does psync prefetch, and how many at a time? What
   changes if `tags` only reads, and you say so with `#[psync::graph(bound = 8, effects(read(tags)))]`?
2. Instead, add `store.touch(key).await?;` after `meta`. What is prefetched now? Why? What would
   `#[psync::speculate]` on the loop change?
3. Predict the report for both of these. Why do they differ?

   ```rust,ignore
   async fn save_all(items: &[Item]) {
       for item in items {
           let bytes = item.json();
           tokio::fs::write("out.json", bytes).await;
       }
   }
   ```

   The second version writes `format!("{}.json", item.id)` instead of `"out.json"`.
4. This function passes the previous size to each lookup. What does psync say?

   ```rust,ignore
   async fn sizes(store: &Store, keys: &[String]) -> u64 {
       let mut total = 0;
       let mut last = 0;
       for key in keys {
           let meta = store.head(key, last).await;
           last = meta.size;
           total += meta.size;
       }
       total
   }
   ```

5. This loop returns at the first big object:

   ```rust,ignore
   async fn first_big(store: &Store, keys: &[String]) -> Option<u64> {
       for key in keys {
           let meta = store.head(key).await;
           if meta.size > 100 {
               return Some(meta.size);
           }
       }
       None
   }
   ```

   Is it rewritten? With 1000 keys, where the first one is big, how many `head` requests does
   the sequential loop make, and how many does the rewritten one make? When would that matter?

<details>
<summary>Answers</summary>

1. As written, nothing:
   ``write unknown (tags) vs read `store` `key` (head), which every iteration performs``.
   `head` is a read verb, but `tags` is not ([Side effects](../safety/effects.md)), so psync
   takes the call as an unclassified write to anything, and the report lists `tags` under
   `unclassified`. Running later items' `head` before an earlier item's `tags` could change
   what they read. Once declared a read, both are prefetched:
   ``prefetch [meta = head()?, tags = tags()?], 8 at a time``. The prefix is every leading
   awaited statement that touches only the item, and `bound = 8` sets how many run at once.
   Declare a read only for a call that really changes nothing. The unit test
   `a_second_lookup_is_prefetched_only_when_declared_a_read` in `psync-graph/src/tests.rs`
   checks both reports.
2. ``prefetch [meta = head()?], 8 at a time``. `touch` is one of the method names psync treats
   as a write to its receiver ([Side effects](../safety/effects.md)), and `head`'s `?` can end
   the loop. A prefetching loop would touch later keys before knowing whether an earlier key
   failed, which sequential code never does. With `#[psync::speculate]` it says
   ``prefetch [meta = head()?, touch()?]``: you have said that touching a key that sequential
   code would not reach is fine.
3. The first stays sequential:
   ``would write file "out.json" (fs::write) in every iteration at once``. Every iteration
   writes the same file, and the last write must win. `#[psync::speculate]` does not change
   this, because it is about exits, not about order. The second is rewritten:
   ``prefetch [bytes = item . json (), fs::write()], 16 at a time; per-item targets checked at run time``.
   The names differ per item, but psync cannot prove that two items never have the same `id`.
   It compares the paths before starting, and falls back to the sequential loop if two are the
   same ([Checking per-item files](../internals/loops.md)).
4. ``reads `last`, which the loop body writes``. Each lookup needs the previous iteration's
   result, so the iterations really are a chain, and the loop stays as written.
5. Yes: ``prefetch [meta = head()], 16 at a time``. The `return` is replayed in order, so the
   function returns the first key's size as before. But all 1000 `head` requests run, at most
   16 at a time, against 1 for the sequential loop. All prefixes complete before the rest of the
   body runs for the first item. That is fine when the big object is usually late, or not there.
   It is wasteful when it is usually early, and harmful against a rate-limited service. Then
   keep the loop sequential with `#[psync::seq]`, or split the keys into batches.
   This count assumes every `head` completes without panicking; a nonterminating lookup can
   prevent the rewritten loop from reaching its first rest.

</details>

The source fixtures in `docs/research/exercise-audit-1668/loops/` are inputs to
`remaining_loop_exercise_reports_match_the_answers` and
`loop_exercise_return_keeps_the_read_prefix` in `psync-graph/src/tests.rs`.
`loop_exercise::all_thousand_prefixes_finish_before_the_first_return` in
`tests/graph.rs` also runs exercise 5 against simulated reads: it checks the
returned size, simulated calls started and completed, and peak calls in flight for
both loops, with the first big item at index 0, at index 517, or absent. The
counters are test observations;
they are not a claim that a real service's reads have no side effects.

## What you can now decide yourself

- Whether a loop will be prefetched: its prefix may touch only the item and what the body binds.
- Why a loop stayed sequential: the report names the loop-carried read or the write that keeps it.
- Whether fission can help: the state the awaited part depends on must be the current item's share.
- How far ahead it runs (`bound`), and whether a guard limits the work to the items that need it.

## Where to start reading

- Todd Mowry, Angela Demke and Orran Krieger, *Automatic compiler-inserted I/O prefetching for out-of-core applications*, OSDI 1996: compiler-inserted I/O prefetching.
- J. Gregory Steffan and Todd Mowry, *The potential for using thread-level data speculation to facilitate automatic parallelization*, HPCA 1998: running later iterations of a sequential loop early.
- Randy Allen and Ken Kennedy, *Optimizing compilers for modern architectures: a dependence-based approach*, 2001: loop distribution (fission) and the dependence tests behind it.

Backward from Mowry et al. to the cache-prefetching work it extends; forward, citations of Steffan and Mowry that mention *I/O* or *prefetch*. [The literature, mapped](../literature.md#speculation-and-external-synchrony) places this line among the others.
