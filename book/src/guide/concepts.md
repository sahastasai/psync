# Basic concepts

This chapter defines the promise psync makes, and then the six words that the rest of the book
uses to keep it: **node**, **edge**, **region**, **barrier**, **chain** and **level**. Every
example comes with the report that psync really prints for it.

## Run it first

The guide's running example is `profile_page` from [Project: concurrency by hand](../by-hand.md),
grown one chapter at a time in
[`examples/profile.rs`](https://github.com/sahastasai/psync/blob/main/examples/profile.rs). It runs
each function as written (`#[psync::graph(off)]`) and with psync, and checks that both return the
same value. Every API call takes 100 ms.

```sh
cargo run --example profile --no-default-features -- concepts
```

```text
concepts: profile_page(7)
  as written                  401 ms  4 calls
  psync                       200 ms  4 calls
```

The same four calls, in half the time. This chapter names the parts of what psync did: the
**nodes** (the four `let`s), the **edge** (`avatar` needs `user`), and the **chains** and
**level** that let `posts` and `friends` run beside `user`.

Here is the graph psync built for it, drawn from its own report. Each column is a **chain** and each band a **level**; the rest of this chapter defines both:

{{#include ../figures/graph-profile_page.svg}}

## What "the same" means

Before any mechanism, the promise. A rewritten function is correct when nobody can tell it from
the one you wrote. Inside the program, that means that after the rewrite:

- every binding has the value it would have had sequentially;
- the function returns the same value, or exits at the same `?`, `return`, `break` or `continue`
  with the same value (see [Early exits and errors](./exits.md));
- ordinary statements run in the same relative order.

What can differ is **work that the sequential code would have skipped after an exit**. That is the
speculation you opt into with the attribute, and the next chapters come back to it.

*Nobody* also includes the servers your function calls, and the other programs that use them. For
servers, psync needs to know which calls commute ([Resource specs](./specs.md)). For other
programs, see the last line of the report below, explained in [The shared world](../safety/shared-world.md).

## Nodes and edges

psync looks at each block of async code one statement at a time. A statement it may move is a
**node**. There are three kinds:

- a `let` binding of an awaited value, or of a cheap pure value (`let key = g * 10;`);
- an awaited expression statement (`client.flush().await;`);
- an ordinary statement with possible side effects, which psync calls an **effect**
  (`out.push(x);`, `total += n;`).

(Two words to keep apart. An *effect* node is a statement of your function, and the JSON report
marks it `"effect": true`. A *side effect*, in the [Safety](../safety/effects.md) part, is what a
call does outside the program, such as writing a file, and the report lists those under
`"effects"`. An effect node may have side effects, and so may an await.)

An **edge** `a -> b` means `b` must wait for `a`. psync adds an edge when one of these holds:

| Reason in the report | Meaning |
|---|---|
| ``reads `x` `` | `b` uses a binding that `a` defines |
| ``rebinds `x` `` / ``shadows `x` `` | the two statements bind the same name, or `b` rebinds a name `a` still reads |
| ``writes `p` `` | one writes a variable or field (`self.groups`) that the other reads or writes |
| `effect order` | both are ordinary statements, which never change order relative to each other |
| ``write file "a" (fs::write) vs read file "a" (fs::read)`` | both touch the same file, service or other outside resource, and one writes ([Side effects](../safety/effects.md)) |
| ``may exit before `op` runs`` | `a` may exit early, and `b` writes something outside the program, which sequential code would then never have done ([Side effects](../safety/effects.md#writes-are-not-speculated)) |

Here is the example from the introduction:

```rust,ignore
#[psync::graph(effects(read(user, posts, avatar, friends)))]
async fn profile_page(api: &Api, user_id: u64) -> Result<Page, Error> {
    let user = api.user(user_id).await?;
    let posts = api.posts(user_id).await?;
    let avatar = api.avatar(&user.avatar_url).await?;
    let friends = api.friends(user_id).await?;
    Ok(Page { user, posts, avatar, friends })
}
```

```text
  region 0:
    n0: user = user()? [await] {read `api` `user_id` (user; spec: `effects(..)` in the attribute)}
    n1: posts = posts()? [await] {read `api` `user_id` (posts; spec: `effects(..)` in the attribute)}
    n2: avatar = avatar()? [await] {read `api` `user . avatar_url` (avatar; spec: `effects(..)` in the attribute)}
    n3: friends = friends()? [await] {read `api` `user_id` (friends; spec: `effects(..)` in the attribute)}
    n0 -> n2 (reads `user`)
    level 0: n0->n2 || n1 || n3
    relies on P11a for `api`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
```

There is one edge: `avatar` reads `user`. Everything else is free. The final `Ok(Page { .. })` is
the block's value, so it stays last.

The last line says that the three chains call `api` at once, and that this is correct only if no
other client of `api` depends on the order of those calls. That is premise P11a, and [The shared
world](../safety/shared-world.md) shows when it fails, and how to check it instead.

## Chains and levels

A node joins the **chain** of its predecessor when nothing else could start sooner by keeping
them apart. In the simplest case, the node has one predecessor, and that predecessor has no other
successor. In the example, `n0 -> n2` is a chain: `avatar` starts the moment `user` arrives. It
does not wait for `posts` or `friends`. Two more cases fuse too:

- a node may have **several predecessors**, if they are all in one chain already;
- a predecessor with **several successors** fuses with the next one if it does not await (a
  cheap binding, such as `let key = format!(..)`), and its other successors wait for that next
  one anyway. Fusing then delays nothing.

[The graph and the schedule](../internals/schedule.md#chain-fusion) gives the exact rule.

Chains are then grouped into **levels**. A chain's level is one past the deepest chain it waits for.
All chains in a level run at the same time, joined together. When the level is done, its bindings
are handed back in program order, and the next level starts. `n0->n2 || n1 || n3` is one level of
three concurrent chains. A chain that never waits (no `.await`, nothing that blocks), and cannot
exit or panic, is not joined: it would run to completion on its first poll, so joining it gains
nothing. It runs first, as written, in a level of its own.

Chains matter. Without them, a per-item pipeline would be held back by its slowest sibling.
Here is the `chains` test from `tests/graph.rs`:

```rust,ignore
#[graph(effects(read(io)))]
async fn chains() -> (u32, u32) {
    let a1 = io(T, 1).await;
    let a2 = io(2 * T, 2).await;
    let b1 = io(2 * T, a1 + 10).await;
    let b2 = io(T, a2 + 10).await;
    (b1, b2)
}
```

`a1 -> b1` and `a2 -> b2` are two chains. Each one takes 3T. Two levels of `a1 || a2` then
`b1 || b2` would take 2T + 2T = 4T. The test checks that the function finishes in 3T.

When edges cross between chains, you get more than one level. In this example two awaits
are hidden inside other statements (an argument of `push` and the scrutinee of a `match`):

```rust,ignore
#[psync::graph(effects(read(len, kind)))]
async fn hoisted(api: &Api, names: Vec<String>) -> Vec<usize> {
    let mut lens = Vec::new();
    lens.push(api.len(&names[0]).await);
    match api.kind(&names[1]).await {
        Kind::A => lens.push(1),
        Kind::B => lens.push(2),
    }
    lens
}
```

```text
  region 0:
    n0: lens = Vec :: new ()
    n1: __psync_h2 = len() [await] {read `api` `names [0]` (len; spec: `effects(..)` in the attribute)}
    n2: lens . push (__psync_h2)
    n3: __psync_s3 = kind() [await] {read `api` `names [1]` (kind; spec: `effects(..)` in the attribute)}
    n4: match __psync_s3 { Kind 
    n0 -> n2 (reads `lens`)
    n1 -> n2 (reads `__psync_h2`)
    n0 -> n4 (reads `lens`)
    n2 -> n4 (writes `lens`)
    n3 -> n4 (reads `__psync_s3`)
    level 0: n0
    level 1: n1 || n3
    level 2: n2
    level 3: n4
    relies on P11a for `api`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
```

psync first moved both awaits into their own bindings (`__psync_h2`, `__psync_s3`). This step
keeps the evaluation order, and [Exposing hidden awaits](../internals/hoisting.md) explains how. The
two requests now run together in level 1, after `Vec::new()`, which never waits. The two `push`es still happen in their original order.

## Regions and barriers

Some statements must stay exactly where they are. psync calls these **barriers**. A barrier splits
the block into separate **regions**. Nodes never move across a barrier, and each region gets its own
graph.

A statement is a barrier when:

| Barrier | Why |
|---|---|
| it acquires something it keeps: an awaited `lock`, `lock_owned`, `read`, `write`, `acquire`, `acquire_owned`, `acquire_many`, `begin`, `transaction` | what runs while the guard is held is the point |
| it awaits a deliberate delay: `sleep`, `sleep_until`, `tick`, `yield_now`, `delay_for` | its position is the point |
| it reads a clock: `now()`, `elapsed()`, `duration_since()` | it measures the waits around it |
| it is marked `#[psync::seq]` | you asked |
| it hides an exit psync cannot rewrite: `?` or `return` inside a macro, `bail!`, `ensure!`, `yield`, `break` with a value | psync cannot defer it |
| it is a `let` without an initializer, an item, a `ref` binding, or a `#[psync::fresh]` binding | it cannot be handed between scopes |
| it is the block's final value expression | it must come last |

Here is a lock:

```rust,ignore
#[psync::graph(effects(read(two, three)))]
async fn with_lock(state: &Mutex<State>, api: &Api) -> u32 {
    let a = api.one().await;
    let mut guard = state.lock().await;
    guard.count += 1;
    drop(guard);
    let b = api.two().await;
    let c = api.three().await;
    a + b + c
}
```

```text
  region 0:
    n0: guard . count += 1 ;
    n1: drop (guard) ;
    n2: b = two() [await] {read `api` (two; spec: `effects(..)` in the attribute)}
    n3: c = three() [await] {read `api` (three; spec: `effects(..)` in the attribute)}
    n0 -> n1 (writes `guard.count`)
    level 0: n0->n1
    level 1: n2 || n3
    relies on P11a for `api`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
  barrier: line 4: `let mut guard = state . lock () . await ;`: awaits `lock`, whose position is meaningful
```

`a` is alone in the region before the lock, so there is nothing for it to overlap with. The lock
stays where it is. After it, the `guard.count += 1; drop(guard);` chain never waits, so it runs
first, as written, and releases the guard as early as before. Then `b` and `c` run together.

A lock acquired *inside* a nested block, and released there, does not make the statement a
barrier:

```rust,ignore
let taken = {
    let mut guard = lock_buffer(&buffer).await;
    std::mem::take(&mut *guard)
};
```

The critical section is contained in the statement, and the lock itself keeps it exclusive. The
`critical_sections_inside_a_statement_may_move` test covers this case.

## Unique handles stay ordered

A `&mut` receiver is one handle. psync treats calls through it as writes, so they stay in order:

```rust,ignore
#[graph(effects(read(hit)))]
async fn twice(&mut self) -> (u32, u32) {
    let a = self.hit().await;
    let b = self.hit().await;
    (a, b)
}
```

```text
  region 0 (unchanged):
    n0: a = hit() [await] {read `self` (hit; spec: `effects(..)` in the attribute)}
    n1: b = hit() [await] {read `self` (hit; spec: `effects(..)` in the attribute)}
    n0 -> n1 (writes `self`)
    level 0: n0->n1
```

`(unchanged)` means psync found nothing to overlap, so it emits the region exactly as written.
Suppose psync had ever missed such an edge. Then the generated code would need two `&mut self`
borrows at once, and it would not compile. It would never race.

## Ordered calls on shared handles

Some calls take `&self` but still have an order you can observe. A channel's `send`, a stream's
`next`, an I/O `write`. psync treats these as writes to their receiver, whatever the receiver is:

```rust,ignore
#[psync::graph(effects(read(one, two)))]
async fn send_both(tx: &Sender<u32>, api: &Api) {
    let a = api.one().await;
    let b = api.two().await;
    tx.send(a).await;
    tx.send(b).await;
}
```

```text
  region 0:
    n0: a = one() [await] {read `api` (one; spec: `effects(..)` in the attribute)}
    n1: b = two() [await] {read `api` (two; spec: `effects(..)` in the attribute)}
    n2: send() [await] {write `tx` `a` (send)}
    n3: send() [await] {write `tx` `b` (send)}
    n0 -> n2 (reads `a`)
    n1 -> n3 (reads `b`)
    n2 -> n3 (writes `tx`)
    level 0: n0->n2 || n1
    level 1: n3
    relies on P11a for `api`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
```

Both requests run together, and `a` is sent as soon as it arrives. `b` is still sent second. The
full list of these methods is in [Reads and writes from tokens](../internals/access.md).

## Prior work and novelty

Overlapping independent waits automatically is not new, and neither is grouping statements into
chains joined in levels:

| Work | What it does | How psync differs |
|---|---|---|
| ReSynchronizer (Arteca, Tip, Schäfer, ECOOP 2021) | Rewrites JavaScript: starts each promise as early as its inputs allow and awaits it as late as possible, within one block. A side-effect analysis, with file-system and network calls in a table, keeps conflicting calls in order. | psync compares effects by *target* (two different files can overlap), works across `?`, `return` and loops, adds run-time gates and certificates, and runs at compile time with no source change. ReSynchronizer's authors say its analysis is unsound; psync's assumptions are listed in [What is checked](../internals/soundness.md). |
| ApplicativeDo (Marlow et al., Haskell 2016) | GHC splits a `do` block into independent segments and joins them, the same shape as psync's chains and levels, decided from the bindings. | ApplicativeDo never reorders effects. psync does, when the effects are independent. |
| Haxl (Marlow et al., ICFP 2014) | Runs the data fetches of both sides of `<*>` concurrently, and batches them. | Haxl forbids observable writes; psync orders them. Haxl batches; psync does not. |
| AutoFutures (KIT, 2012) | Turns independent consecutive Java calls into futures. | AutoFutures has no effect model (its ImageJ port needed a hand fix); psync's effect table exists for exactly that. |

**What is new here** is the combination: Rust, at compile time, effects by target, and a join
that is one future on the caller's task, so the chains may borrow and need no runtime.
**Where the speedup comes from:** the sum of the waits becomes the longest chain per level; see
the figure in [What is new, and what is not](../novelty.md#where-the-speedup-comes-from).

## Exercises

Predict the report, then check with `psync-expand FILE LINE`
([Environment variables and tools](../reference/tools.md)) on a file holding the function. The
types need not exist: the macro reads tokens.

1. In `profile_page`, change the second line to `let posts = api.posts(user.id).await?;`. Which
   edges are there now? How many levels? If every call takes time T, how long does the function
   take, against 4T sequentially?
2. In `chains`, change `b1` to `let b1 = io(2 * T, a1 + a2).await;`. Which chains and levels
   does psync build? How long does the function take now, and how long sequentially?
3. Put `let t = std::time::Instant::now();` between `b` and `c` in this function:

   ```rust,ignore
   #[psync::graph(effects(read(one, two, three, four)))]
   async fn with_clock(api: &Api) -> u32 {
       let a = api.one().await;
       let b = api.two().await;
       let c = api.three().await;
       let d = api.four().await;
       a + b + c + d
   }
   ```

   How many regions are there, and which calls run together?
4. In `send_both`, send `b` on a second channel, `rx.send(b).await`. What happens to the edge
   `n2 -> n3`, and to the levels?

<details>
<summary>Answers</summary>

1. Two edges: `n0 -> n1` and `n0 -> n2` (both read `user`). `n0` now has two successors, so it
   fuses with neither, and there are two levels: `n0 || n3`, then `n1 || n2`. That takes 2T,
   against 4T sequentially.
2. `b1` now reads both `a1` and `a2`, so it can join neither chain. `b2` reads `a2`, but `a2` now
   has two successors, so it does not fuse either. There are two levels, `n0 || n1` and then
   `n2 || n3`. That takes max(T, 2T) + max(2T, T) = 4T, against 6T sequentially. This is also the
   best any schedule can do here, because `b1` cannot start before `a2` ends at 2T.
3. Two regions, because reading the clock is a barrier. `a || b` run together before it, and
   `c || d` after it. The clock reads the time between the two pairs, as it did sequentially.
4. The edge disappears: the two sends are on different receivers. The level becomes
   `n0->n2 || n1->n3`: each value is sent as soon as it arrives. The side effects in braces,
   ``{write `rx` `b` (send)}``, name the receiver each send writes to.

</details>

## What you can now decide yourself

- From a report, which statements of a region wait for which, and why: each edge names its reason.
- Whether a statement will move: only nodes move, and only within their region, between barriers.
- Whether a speedup is possible at all: a region whose levels each hold one chain gains nothing.
- Whether the rewrite still keeps the promise for your servers and other clients: that rests on
  the commutativity of the calls, and on the "relies on P11a" line.

## Where to start reading

- A. J. Bernstein, *Analysis of programs for parallel processing*, IEEE Transactions on Electronic Computers, 1966: when two blocks may run in parallel.
- Jeanne Ferrante, Karl Ottenstein and Joe Warren, *The program dependence graph and its use in optimization*, ACM TOPLAS, 1987: dependence graphs.
- Simon Marlow, Simon Peyton Jones, Edward Kmett and Andrey Mokhov, *Desugaring Haskell's do-notation into applicative operations*, Haskell Symposium 2016: joining independent segments of sequential-looking code.
- Ellen Arteca, Frank Tip and Max Schäfer, *Enabling additional parallelism in asynchronous JavaScript applications*, ECOOP 2021: automatic await overlap, with an effect table.

Backward from ApplicativeDo to Haxl; forward, papers citing ReSynchronizer that mention *async* or *promises*. [The literature, mapped](../literature.md#dependence-and-traces) places this line among the others.
