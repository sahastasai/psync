# Project: the compiler by hand

The chapters of this part each describe one stage of the pipeline. This project runs all of them,
on paper, on one function: you classify its statements, list what each reads, draw the edges, build
the chains and levels, and write the code psync would generate. Then you run the real macro and
compare. Every answer is behind a fold; try each stage before you open it.

You need nothing beyond the earlier chapters of this part. [Project: concurrency by
hand](../by-hand.md) did the same from the user's side, without the compiler's rules: if you have
not read it, start there.

## The function

A shop builds a price quote. It fetches the order, then the customer, the stock and the exchange
rates the order needs, and prices the items:

```rust,ignore
#[psync::graph(effects(read(order, customer, stock, rates)))]
async fn quote(api: &Api, id: u64) -> Result<Quote, Error> {
    let order = api.order(id).await?;
    let customer = api.customer(order.customer_id).await?;
    let stock = api.stock(&order.items).await?;
    let rates = api.rates(&order.currency).await?;
    let total = price(&order.items, &rates);
    Ok(Quote { customer, stock, total })
}
```

`effects(read(..))` declares the four calls reads: they change nothing a later call could see
([Resource specs](../guide/specs.md)). `price` is an ordinary function, declared nowhere.

## Stage 1: classify

For each of the six statements, decide: node or barrier? For each node, is it an ordinary
statement (an *effect*, in [Classifying statements](./classification.md)), and may it exit?

<details>
<summary>Answer</summary>

| Statement | Class | Effect | Exits |
|---|---|---|---|
| `let order = ...await?` | node | no: a `let` that awaits | yes, `?` |
| `let customer = ...await?` | node | no | yes |
| `let stock = ...await?` | node | no | yes |
| `let rates = ...await?` | node | no | yes |
| `let total = price(..)` | node | yes: a `let` that does not await, and `price(..)` is not pure | no |
| `Ok(Quote { .. })` | barrier: the block's value | | |

None of the barrier rules applies to the first five: no lock, no clock, no delay, no `ref`
pattern, no hint. `price` is a call psync cannot see into, and not one of the constructors
`is_pure` accepts, so `total` keeps its order with other ordinary statements, and counts as a
statement that may change something. The region is the five nodes, `n0` to `n4`.

</details>

## Stage 2: reads and writes

Write down, for each node, the names it defines and the access paths it reads and writes
([Reads and writes from tokens](./access.md)).

<details>
<summary>Answer</summary>

| Node | Defines | Reads | Writes |
|---|---|---|---|
| `n0` | `order` | `api`, `id` | nothing |
| `n1` | `customer` | `api`, `order.customer_id` | nothing |
| `n2` | `stock` | `api`, `order.items` | nothing |
| `n3` | `rates` | `api`, `order.currency` | nothing |
| `n4` | `total` | `order.items`, `rates` | nothing it can name |

A method call on `api`, a binding not declared `mut`, counts as a read of it. The four awaited calls also carry their declared effect, a read of a service named after
the call. `n4` passes `&order.items` and `&rates`, which are reads; what `price` does inside is
invisible.

</details>

## Stage 3: edges

Go through every pair `(i, j)` with `i < j`, and apply the rules of
[Edges](./access.md#edges) in order. Write each edge with the first rule that gives it.

<details>
<summary>Answer</summary>

```text
n0 -> n1 (reads `order`)
n0 -> n2 (reads `order`)
n0 -> n3 (reads `order`)
n0 -> n4 (reads `order`)
n1 -> n4 (may exit before `total = price (& order . items …` runs)
n2 -> n4 (may exit before `total = price (& order . items …` runs)
n3 -> n4 (reads `rates`)
```

- `n0` defines `order`, and every later node reads it: data flow.
- `n1`, `n2` and `n3` have no edge between them. They define different names, they only read,
  and their effects are declared reads. Two reads never conflict.
- `n4` reads `rates`, so `n3 -> n4` is data flow. `n1` and `n2` give it no data, but each may
  exit, and `n4` calls a function psync cannot see into. Sequential code would not have called
  `price` if `customer` failed, and `price` might write a global, a log or a file. So `n4` waits
  for them too: rule 6, exit before a write.

</details>

## Stage 4: chains and levels

Fuse nodes into chains with the rules of [Chain fusion](./schedule.md#chain-fusion), then give
each chain its level. What is the release level of each chain that may exit?

<details>
<summary>Answer</summary>

- `n0` has four successors and awaits, so none of them may fuse into its chain: `n1`, `n2` and
  `n3` each start a chain.
- `n4`'s last predecessor is `n3`, but its other predecessors, `n0`, `n1` and `n2`, are not in
  `n3`'s chain. `n4` starts a chain of its own.
- Levels: `n0` waits for nothing, level 0. `n1`, `n2` and `n3` wait only for `n0`, level 1. `n4`
  waits for level 1, so it is level 2.
- Releases: every statement before `n1`, `n2` and `n3` is `n0`, which ran at level 0. So each
  chain's release is its own level, and their errors are re-raised right after level 1.

```text
level 0: n0
level 1: n1 || n2 || n3
level 2: n4
```

If `order` takes 50 ms, `customer` 80 ms, `stock` 120 ms and `rates` 60 ms, the function as written
takes 310 ms. The schedule takes 50 + 120 = 170 ms: level 1 lasts as long as its slowest chain.

</details>

## Stage 5: write the code

Write the function as psync would generate it, using only `std`: `pin!`, `poll_fn` and an `Option`
per chain, as in `profile_page_by_hand` in
[`examples/by_hand.rs`](https://github.com/sahastasai/psync/blob/main/examples/by_hand.rs). Keep
the exits in program order.

<details>
<summary>Answer</summary>

```rust,ignore
async fn quote_by_hand(api: &Api, id: u64) -> Result<Quote, Error> {
    // Level 0: one chain, so the statement as written.
    let order = api.order(id).await?;
    // Level 1: three chains, joined. Each keeps its `Result`; nothing is raised yet.
    let (customer, stock, rates) = {
        let mut f0 = pin!(async { api.customer(order.customer_id).await });
        let mut f1 = pin!(async { api.stock(&order.items).await });
        let mut f2 = pin!(async { api.rates(&order.currency).await });
        let (mut out0, mut out1, mut out2) = (None, None, None);
        poll_fn(|cx| {
            if out0.is_none() && let Poll::Ready(v) = f0.as_mut().poll(cx) {
                out0 = Some(v);
            }
            if out1.is_none() && let Poll::Ready(v) = f1.as_mut().poll(cx) {
                out1 = Some(v);
            }
            if out2.is_none() && let Poll::Ready(v) = f2.as_mut().poll(cx) {
                out2 = Some(v);
            }
            if out0.is_some() && out1.is_some() && out2.is_some() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
        (out0.unwrap(), out1.unwrap(), out2.unwrap())
    };
    // The release: re-raise in program order, so `customer`'s error wins over `stock`'s.
    let customer = customer?;
    let stock = stock?;
    let rates = rates?;
    // Level 2.
    let total = price(&order.items, &rates);
    Ok(Quote { customer, stock, total })
}
```

The futures live in the inner block, so their borrows of `order` end before level 2 runs. Here
nothing later moves `order`, but [Emitting a level](./schedule.md#emitting-a-level) explains why
psync always does this.

</details>

## Stage 6: compare with the macro

Now let psync do it. `psync-expand` runs the macro outside the compiler, on a file and the line of
the function:

```sh
cargo run -p psync-graph --features cli --bin psync-expand -- quote.rs 2
```

It prints JSON. Its `explain` field is the report you would get from `#[psync::graph(explain)]`:

```rust,ignore
#[psync::graph(effects(read(order, customer, stock, rates)))]
async fn quote(api: &Api, id: u64) -> Result<Quote, Error> {
    let order = api.order(id).await?;
    let customer = api.customer(order.customer_id).await?;
    let stock = api.stock(&order.items).await?;
    let rates = api.rates(&order.currency).await?;
    let total = price(&order.items, &rates);
    Ok(Quote { customer, stock, total })
}
```

```text
  region 0:
    n0: order = order()? [await] {read `api` `id` (order; spec: `effects(..)` in the attribute)}
    n1: customer = customer()? [await] {read `api` `order . customer_id` (customer; spec: `effects(..)` in the attribute)}
    n2: stock = stock()? [await] {read `api` `order . items` (stock; spec: `effects(..)` in the attribute)}
    n3: rates = rates()? [await] {read `api` `order . currency` (rates; spec: `effects(..)` in the attribute)}
    n4: total = price (& order . items …
    n0 -> n1 (reads `order`)
    n0 -> n2 (reads `order`)
    n0 -> n3 (reads `order`)
    n0 -> n4 (reads `order`)
    n1 -> n4 (may exit before `total = price (& order . items …` runs)
    n2 -> n4 (may exit before `total = price (& order . items …` runs)
    n3 -> n4 (reads `rates`)
    level 0: n0
    level 1: n1 || n2 || n3
    level 2: n4
    relies on P11a for `api`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
```

Check your stages 1 to 4 against it line by line. The last line is a premise, not an edge: the
three calls of level 1 reach one service at once, which is correct only if no other client depends
on their order ([The shared world](../safety/shared-world.md)).

The `expanded` field is the generated code, about 190 lines for this function. Read it next to your
stage 5. It has the same shape, and these differences:

- **Markers.** `stmt_at::<1, 0>(&__PSYNC_SITE_1)` before each statement, and the constant
  `__PSYNC_PLAN_1 = "0;1|2|3;4 gates "`, which is your stage 4 written as chains (`|`) and levels
  (`;`). They cost nothing at run time. `cargo psync check` reads them back from the compiled code
  ([Checking rewrites](../safety/check.md)).
- **`?` inside a chain.** Your chains returned their `Result` whole. psync's split it with
  `Branch::branch`: the value goes on, and the residual is stored in an exit slot
  (`__psync_e0_0_0`) while the chain stops with `break '__psync_chain0`. That works for any number
  of `?` in one chain, and for `Option` as well as `Result`
  ([`Branch` and `Rethrow`](./codegen.md#branch-and-rethrow)).
- **Panics.** Each chain is wrapped in `maybe_done_at::<..>`, which catches a panic, and an
  `AtomicUsize` records which statement of the chain was running. The panic is resumed in program
  order, at that statement's place among the exits, as a sequential run would have panicked there.
- **Re-raising.** `Rethrow::rethrow(r)?` replays each stored exit through the function's own `?`,
  so the `From` conversion is the one the original `?` would have run.

## Exercises

Work each one by hand first: edges, levels, and what changes. The reports in the answers are
checked against psync on every build of this book.

1. The caller wants a record of every quote it asked for. Add a parameter `audit: &mut Vec<u64>`
   and the line `audit.push(id);` right after `order`. Where may psync run the push?
2. Move the call to the clock `let started = Instant::now();` between `customer` and `stock`,
   and make `rates` take no argument (`api.rates()`). How many regions are there, and what runs
   at once?
3. Add a guard after `order`: `if order.items.is_empty() { return Err(Error::Empty); }`. May
   `customer`, `stock` and `rates` start before the guard is decided? If the order is empty, what
   does the function return, and which calls ran?
4. In stage 4, why is `total` not fused into `rates`'s chain, though it is `rates`'s only
   successor and reads it?

<details>
<summary>Answers</summary>

1. The push is an ordinary statement that writes `audit`, and `order` may exit. Sequential code
   returns `order`'s error without pushing, and the caller would see the push. So it waits for
   `order`. It also keeps its order with `total`, the other ordinary statement:

   ```rust,ignore
   #[psync::graph(effects(read(order, customer, stock, rates)))]
   async fn quote(api: &Api, audit: &mut Vec<u64>, id: u64) -> Result<Quote, Error> {
       let order = api.order(id).await?;
       audit.push(id);
       let customer = api.customer(order.customer_id).await?;
       let stock = api.stock(&order.items).await?;
       let rates = api.rates(&order.currency).await?;
       let total = price(&order.items, &rates);
       Ok(Quote { customer, stock, total })
   }
   ```

   ```text
     region 0:
       n0: order = order()? [await] {read `api` `id` (order; spec: `effects(..)` in the attribute)}
       n1: audit . push (id) ;
       n2: customer = customer()? [await] {read `api` `order . customer_id` (customer; spec: `effects(..)` in the attribute)}
       n3: stock = stock()? [await] {read `api` `order . items` (stock; spec: `effects(..)` in the attribute)}
       n4: rates = rates()? [await] {read `api` `order . currency` (rates; spec: `effects(..)` in the attribute)}
       n5: total = price (& order . items …
       n0 -> n1 (may exit before `audit . push (id)` runs)
       n0 -> n2 (reads `order`)
       n0 -> n3 (reads `order`)
       n0 -> n4 (reads `order`)
       n0 -> n5 (reads `order`)
       n1 -> n5 (effect order)
       n2 -> n5 (may exit before `total = price (& order . items …` runs)
       n3 -> n5 (may exit before `total = price (& order . items …` runs)
       n4 -> n5 (reads `rates`)
       level 0: n0
       level 1: n1
       level 2: n2 || n3 || n4
       level 3: n5
       relies on P11a for `api`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
   ```

   Level 1 awaits nothing, so it costs no time: still 170 ms. psync once got this wrong, and
   pushed before fetching the order. Test `a_failed_order_leaves_the_audit_untouched` in
   `tests/write_before_exit.rs` keeps it right.
2. Reading the clock is a barrier: its position is meaningful. It splits the function into two
   regions, and nothing moves across it. In the first, `customer` reads `order`, so nothing
   overlaps and psync leaves it alone. In the second, `stock` and `rates` run at once, and `total`
   waits for both:

   ```rust,ignore
   #[psync::graph(effects(read(order, customer, stock, rates)))]
   async fn quote(api: &Api, id: u64) -> Result<Quote, Error> {
       let order = api.order(id).await?;
       let customer = api.customer(order.customer_id).await?;
       let started = Instant::now();
       let stock = api.stock(&order.items).await?;
       let rates = api.rates().await?;
       let total = price(&order.items, &rates);
       Ok(Quote { customer, stock, total, took: started.elapsed() })
   }
   ```

   ```text
     region 0 (unchanged):
       n0: order = order()? [await] {read `api` `id` (order; spec: `effects(..)` in the attribute)}
       n1: customer = customer()? [await] {read `api` `order . customer_id` (customer; spec: `effects(..)` in the attribute)}
       n0 -> n1 (reads `order`)
       level 0: n0->n1
     region 1:
       n0: stock = stock()? [await] {read `api` `order . items` (stock; spec: `effects(..)` in the attribute)}
       n1: rates = rates()? [await] {read `api` (rates; spec: `effects(..)` in the attribute)}
       n2: total = price (& order . items …
       n0 -> n2 (may exit before `total = price (& order . items …` runs)
       n1 -> n2 (reads `rates`)
       level 0: n0 || n1
       level 1: n2
       relies on P11a for `api`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
     barrier: line 5: `let started = Instant :: now () ;`: reads the clock, whose position is meaningful
   ```

   Nodes are numbered from `n0` in each region. With the timings of stage 4: 50 + 80, then 120,
   250 ms. Without the barrier, `rates` could have started with `order`.
3. Yes. The guard is an ordinary statement that may exit, but it changes nothing, and the three
   calls are declared reads: running a read that turns out not to be needed is harmless. They all
   start once `order` is back:

   ```rust,ignore
   #[psync::graph(effects(read(order, customer, stock, rates)))]
   async fn quote(api: &Api, id: u64) -> Result<Quote, Error> {
       let order = api.order(id).await?;
       if order.items.is_empty() {
           return Err(Error::Empty);
       }
       let customer = api.customer(order.customer_id).await?;
       let stock = api.stock(&order.items).await?;
       let rates = api.rates(&order.currency).await?;
       let total = price(&order.items, &rates);
       Ok(Quote { customer, stock, total })
   }
   ```

   ```text
     region 0:
       n0: order = order()? [await] {read `api` `id` (order; spec: `effects(..)` in the attribute)}
       n1: if order . items . is_em?
       n2: customer = customer()? [await] {read `api` `order . customer_id` (customer; spec: `effects(..)` in the attribute)}
       n3: stock = stock()? [await] {read `api` `order . items` (stock; spec: `effects(..)` in the attribute)}
       n4: rates = rates()? [await] {read `api` `order . currency` (rates; spec: `effects(..)` in the attribute)}
       n5: total = price (& order . items …
       n0 -> n1 (reads `order`)
       n0 -> n2 (reads `order`)
       n0 -> n3 (reads `order`)
       n0 -> n4 (reads `order`)
       n0 -> n5 (reads `order`)
       n1 -> n5 (may exit before `total = price (& order . items …` runs)
       n2 -> n5 (may exit before `total = price (& order . items …` runs)
       n3 -> n5 (may exit before `total = price (& order . items …` runs)
       n4 -> n5 (reads `rates`)
       level 0: n0
       level 1: n1 || n2 || n3 || n4
       level 2: n5
       relies on P11a for `api`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
   ```

   For an empty order the function returns `Err(Error::Empty)`, as written: the guard's `return`
   is the first exit in program order, so it is replayed before any error of the three calls.
   All three calls ran, and their results are dropped. `price` did not run.
4. Fusion needs every predecessor of `total` to be in `rates`'s chain, so that running the chain
   means its inputs are ready. `total` also waits for `order`, `customer` and `stock`, which are
   in other chains. Putting `total` at the end of `rates`'s chain would start it before
   `customer` and `stock` had finished.

</details>

## What you can now decide yourself

- Whether two statements of your own may overlap, by running the six stages on paper.
- Why psync's report has each edge it has: every edge names the first rule that gave it.
- What the generated code adds to a hand-written join, and why: exit slots for any number of `?`,
  caught panics, and markers for the compiler's check.

## Where to start reading

- Alfred Aho, Monica Lam, Ravi Sethi and Jeffrey Ullman, *Compilers: Principles, Techniques, and Tools*, 2nd edition, 2006, chapter 10, instruction-level parallelism: the same steps on machine instructions.
- Jeanne Ferrante, Karl Ottenstein and Joe Warren, *The program dependence graph and its use in optimization*, ACM TOPLAS, 1987: the graph of stage 3.

Forward from Ferrante et al., papers on *list scheduling* lead to the levels of stage 4. [The literature, mapped](../literature.md#dependence-and-traces) places this line among the others.
