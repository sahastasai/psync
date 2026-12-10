# Hints

psync reads tokens, and some things you know cannot be seen in tokens. Four hint attributes tell
psync what you know. (A fifth, `#[psync::par]`, marks a slow call worth a thread in
[synchronous code](../phase2/using.md); this chapter is about async functions.) Inside a `#[psync::graph]` function, psync reads them and removes them from
its output, which matters: stable Rust does not allow a custom attribute on a statement or an
expression. Outside a `#[psync::graph]` function, a hint on a `let` or a `for` loop is a compile
error:

```text
error[E0658]: custom attributes cannot be applied to statements
```

Inside one, the graph macro reads the hint and removes it before the compiler sees it.

| Hint | Goes on | Means |
|---|---|---|
| `#[psync::seq]` | a statement | keep this statement exactly where it is |
| `#[psync::fresh]` | a `let` | each concurrent chain evaluates the initializer again, instead of sharing the value |
| `#[psync::independent]` | a `for` or `while` loop, or a statement | on a loop: iterations do not depend on each other, even where psync cannot prove it. On a statement: its outside effects commute with the others' |
| `#[psync::speculate]` | a statement, a loop, or the function (`#[psync::graph(speculate)]`) | its writes may run before an earlier statement that might exit, because doing them anyway is harmless |

## Run it first

The guide's running example is `profile_page` from [Project: concurrency by hand](../by-hand.md),
grown one chapter at a time in
[`examples/profile.rs`](https://github.com/sahastasai/psync/blob/main/examples/profile.rs). It runs
each function as written (`#[psync::graph(off)]`) and with psync, and checks that both return the
same value. Every API call takes 100 ms. Here, the page also records the visit, in another service:

```sh
cargo run --example profile --no-default-features -- hints
```

```text
hints: visit(7), a write after a `?`
  as written                  300 ms  3 calls
  psync                       200 ms  3 calls
  psync, #[psync::speculate]  100 ms  3 calls
```

```rust,ignore
#[psync::graph(effects(read(user, posts, avatar, friends)))]
async fn visit_speculated(api: &Api, visits: &Visits, user_id: u64) -> Result<Vec<String>, Error> {
    let user = api.user(user_id).await?;
    #[psync::speculate]
    visits.write_visit(user_id).await?;
    let posts = api.posts(user_id).await?;
    Ok(posts.into_iter().map(|p| format!("{}: {p}", user.name)).collect())
}
```

psync's report for it:

```text
region 0:
  n0: user = user()? [await] {read `api` `user_id` (user; spec: `effects(..)` in the attribute)}
  n1: write_visit()? [await] {write `visits` `user_id` (write_visit)}
  n2: posts = posts()? [await] {read `api` `user_id` (posts; spec: `effects(..)` in the attribute)}
  level 0: n0 || n1 || n2
  relies on P11a for `api`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
```

Without the hint, `posts` runs beside `user`, but `write_visit` waits for `user`. It is a write,
and if `user` fails, the sequential code never records the visit. With `#[psync::speculate]` you
say that recording a visit for a page that then fails is harmless, and all three calls overlap.
psync cannot know that from the tokens; this chapter is about the facts only you can supply.

The two graphs psync built, drawn from its reports. Without the hint, an edge holds the write until `user`'s `?` has passed; with it, the write is dashed (speculated) and has no edge:

{{#include ../figures/graph-visit.svg}}

{{#include ../figures/graph-visit_speculated.svg}}

## Definitions

- A **hint** is an attribute on one statement or loop inside a `#[psync::graph]` function. It
  tells psync a fact that tokens cannot show, and psync removes it from its output.
- `seq` says: keep this statement in place.
- `fresh` says: this value can be re-created cheaply, so give each branch its own.
- `independent` says: this loop's carried state does not make its iterations depend on each other.
- `speculate` says: this write may run before an earlier exit, because running it when sequential
  code would not have is harmless.

Each one is a claim you make. psync trusts it, and [What is checked, what is
assumed](../internals/soundness.md) lists it among the assumptions.

## Reading the report, in one box

Every hint answer starts from the report that `#[psync::graph(explain)]` or `psync-expand FILE
LINE` prints ([Reading the report](./explain.md) has the whole format):

```text
  region 0 (unchanged):                    a stretch of the function psync scheduled; "(unchanged)": it runs as written
    n0: x = post_search()? [await] {..}    one statement (a node), with what it does to the outside world in {..}
    n1: y = post_search()? [await] {..}
    n0 -> n1 (reason)                      an edge: n1 must wait for n0, and why
    level 0: n0->n1                        "->" joins nodes into one chain, run in order;
                                           "||" separates chains that run at the same time
```

A **chain** is a run of nodes that must stay in order. A **level** is a set of chains that run
concurrently. Levels run one after another. `level 0: n0 || n1` is what you want to see.

### When two effects conflict

The reason for an edge is often two effects on the outside world. Two effects conflict, and keep
their order, when all three of these hold:

1. **the same resource**: the same file system, or the same service handle (`es`, `self.client`);
2. **at least one writes**: two reads never conflict;
3. **the targets may be the same.** Two different string literals (`"index.html"` and
   `"draft.html"`) are known to differ, so they do not conflict. A variable or an expression
   (`a` and `b`, `KeyBackupContent { .. }`) could hold the same value, so psync assumes they
   may.

So `store.get("index.html")` and `store.delete("draft.html")` have no effect edge, but
`es.post_search(a)` and `es.post_search(b)` do: `post_search` writes, by its name, and `a` may
equal `b`. [Side effects](../safety/effects.md) has the full rules.

One rule is about memory, not the outside world, and it explains many edges: a `&mut` handle
passed to a call counts as a **memory write** of that handle, because the call may change what
is behind it. The report shows it as ``writes `pool` ``, and no hint can remove it
([Unique handles stay ordered](./concepts.md#unique-handles-stay-ordered)).

## Which hint, if any?

Read the report first (`#[psync::graph(explain)]` or `psync-expand`). Every edge has a reason,
and the reason tells you which hint, if any, applies:

<figure class="psync-figure psync-chart">
<svg viewBox="0 0 660 330" role="img" aria-label="Decision diagram: find the edge's reason in the report, then pick the hint for that reason" style="max-width:660px;width:100%;font-size:13px">
  <defs><marker id="dec-ar" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0,0 L10,5 L0,10 z" fill="currentColor"/></marker></defs>
  <rect x="210" y="10" width="240" height="40" rx="20" fill="none" stroke="currentColor" stroke-width="1.6"/>
  <text x="330" y="35" text-anchor="middle" fill="currentColor">the edge's reason in the report</text>
  <g stroke="currentColor" stroke-width="1.4" fill="none">
    <path d="M250 50 L80 98" marker-end="url(#dec-ar)"/>
    <path d="M300 50 L250 98" marker-end="url(#dec-ar)"/>
    <path d="M360 50 L420 98" marker-end="url(#dec-ar)"/>
    <path d="M410 50 L590 98" marker-end="url(#dec-ar)"/>
  </g>
  <g fill="currentColor">
    <text x="80" y="118" text-anchor="middle" font-family="monospace" font-size="12">reads / writes `x`</text>
    <text x="250" y="118" text-anchor="middle" font-family="monospace" font-size="12">write .. vs write ..</text>
    <text x="420" y="118" text-anchor="middle" font-family="monospace" font-size="12">may exit before ..</text>
    <text x="590" y="118" text-anchor="middle" font-family="monospace" font-size="12">no edge, but</text>
    <text x="590" y="134" text-anchor="middle" font-family="monospace" font-size="12">order matters</text>
  </g>
  <g fill="currentColor" font-size="12.5">
    <text x="80" y="160" text-anchor="middle">a real data dependency</text>
    <text x="250" y="160" text-anchor="middle">same resource, both</text>
    <text x="250" y="176" text-anchor="middle">touched: do they commute?</text>
    <text x="420" y="160" text-anchor="middle">is doing the write anyway</text>
    <text x="420" y="176" text-anchor="middle">harmless?</text>
    <text x="590" y="160" text-anchor="middle">a rule psync</text>
    <text x="590" y="176" text-anchor="middle">cannot see</text>
  </g>
  <g stroke="currentColor" stroke-width="1.4" fill="none">
    <path d="M80 186 L80 226" marker-end="url(#dec-ar)"/>
    <path d="M250 186 L250 226" marker-end="url(#dec-ar)"/>
    <path d="M420 186 L420 226" marker-end="url(#dec-ar)"/>
    <path d="M590 186 L590 226" marker-end="url(#dec-ar)"/>
  </g>
  <g font-weight="600">
    <text x="80" y="246" text-anchor="middle" fill="currentColor">no hint</text>
    <text x="250" y="246" text-anchor="middle" fill="var(--psync-series-2)">yes: independent</text>
    <text x="420" y="246" text-anchor="middle" fill="var(--psync-series-2)">yes: speculate</text>
    <text x="590" y="246" text-anchor="middle" fill="var(--psync-series-2)">seq</text>
  </g>
  <g fill="currentColor" opacity="0.75" font-size="12">
    <text x="80" y="266" text-anchor="middle">restructure the code; a</text>
    <text x="80" y="282" text-anchor="middle">cheap shared &amp;mut can be</text>
    <text x="80" y="298" text-anchor="middle">un-shared with fresh</text>
    <text x="250" y="266" text-anchor="middle">no: leave it</text>
    <text x="420" y="266" text-anchor="middle">no (payments, deletes,</text>
    <text x="420" y="282" text-anchor="middle">messages): leave it</text>
    <text x="590" y="266" text-anchor="middle">rate limits, audit logs,</text>
    <text x="590" y="282" text-anchor="middle">business order</text>
  </g>
</svg>
<figcaption>Each hint answers one reason. When two reasons join the same two statements, the report shows the second only after you answer the first: it needs both hints.</figcaption>
</figure>

What each hint costs you:

| Hint | What you promise | Who checks it |
|---|---|---|
| `seq` | nothing | nothing needs to: it only adds order |
| `fresh` | evaluating the initializer again gives an equally good value | the borrow checker checks the copies; the rest is your promise |
| `independent` | the statement's outside effects commute with the others' | nobody: the proof and `cargo psync check` take it as true |
| `speculate` | performing the write when sequential code would have stopped first is harmless | nobody, as above |

[Adding a hint](../contributing/hints.md) follows each hint through the code and the proof.

## `#[psync::seq]`

Use `seq` when the order of two statements matters for a reason psync cannot see. For example, two
requests to a rate-limited API, an audit log, or a call that must happen before another for
business reasons:

```rust,ignore
#[graph]
async fn pinned() -> u32 {
    let a = io(T, 1).await;
    #[psync::seq]
    let b = io(T, 2).await;
    a + b
}
```

The marked statement is a barrier. It splits the block into regions, and nothing moves across it.
In the `seq_marker_keeps_order` test, the peak number of awaits in flight is 1.

## `#[psync::fresh]`

A shared `&mut` stops concurrency. When the value behind it can be re-created cheaply, for example a
connection checked out of a pool, `fresh` gives each branch its own copy:

```rust,ignore
#[graph]
async fn fresh_pool(context: &Context) -> Result<u32, Error> {
    #[psync::fresh]
    let pool = &mut context.pool();
    let a = read_row(pool, 1).await?;
    let b = read_row(pool, 2).await?;
    Ok(a + b)
}
```

```text
  region 0:
    n0: a = read_row()? [await] {read service `pool` (read_row)}
    n1: b = read_row()? [await] {read service `pool` (read_row)}
    level 0: n0 || n1
    relies on P11a for unnamed services (1 pair(s)): no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
```

Each chain begins with its own `let pool = &mut context.pool();`. Uses of `pool` do not count as
conflicts: psync draws no edge for `pool` at all, because each chain will have its own. The
`let pool` itself is a barrier, so it runs first and stays out of the region, which is why the
report starts at `n0: a = ..`. The `{read service `pool`}` effect is `read_row`'s own: a read,
by its name. Without the hint, the `let` would be node `n0`, the two reads `n1` and `n2`, and the
shared `&mut` would add the memory edge ``writes `pool` ``. Without the hint, both reads would go through the same `&mut` and stay sequential. In the audit,
this hint was needed once, for a Lemmy handler (`web-16`). Four other findings needed `independent` on a
loop. Five more have needed a hint since psync started tracking side effects: `speculate` where a
loop writes behind a `?`, or `independent` (or `effects(..)`) where two calls on one resource
really commute. [Side effects](../safety/effects.md#what-the-audit-found) lists them.

Only use `fresh` when evaluating the initializer again is correct. It is wrong if the branches must
share one transaction, or must see each other's writes.

## `#[psync::independent]`

`independent` on a loop tells psync to skip its loop-carried-state checks. Use it when:

- **The state is a cache or dedupe structure.** Two iterations touching the same key would only
  repeat work:

  ```rust,ignore
  #[psync::independent]
  for k in keys {
      if !cache.contains_key(&k) {
          let v = io(T, k * 2).await;
          cache.insert(k, v);
      }
  }
  ```

- **The loop is a `while` loop.** psync never rewrites `while` loops without the hint, because it
  cannot see from tokens that the condition depends only on the statements before the first await
  (see [Loops](./loops.md#while-loops)).

- **An API's independence needs knowledge psync lacks.** For example, writes to different keys of a
  store, through a handle psync treats as shared.

`independent` does not turn off the borrow checker. If the iterations really need the same `&mut`
at once, the code still fails to compile.

On an ordinary statement, `independent` says that its effects on outside resources commute with
those of the statements around it. Two writes to different event types through one client are an
example (finding `app-19` in matrix-rust-sdk):

```rust,ignore
self.client.account().set_account_data(KeyBackupContent { enabled: true }).await?;
#[psync::independent]
#[psync::speculate]
self.client.account().set_account_data(BackupDisabledContent { disabled: false }).await?;
```

Data dependencies between the statements still hold.

## `#[psync::speculate]`

psync does not run a recognized write (a `put`, `delete`, `upload`, file write or process) before
an earlier statement that may exit, and it does not prefetch a loop's writes when the loop can end
early. `speculate` lifts that rule for one statement, one `for` loop, or (as
`#[psync::graph(speculate)]`) a whole function:

```rust,ignore
let mut published = BTreeSet::new();
#[psync::speculate] // an upload sequential code would have skipped does no harm
for upload in uploads {
    if published.insert(upload.clone()) {
        client.put_blob(upload).await?;
    }
}
```

Use it when performing the write although sequential code would have stopped first is harmless:
idempotent uploads, cache fills, PUTs of the same value. Do not use it for payments, deletes or
messages. See [Side effects](../safety/effects.md).

## When to reach for `off`

When a function cannot be made correct with hints, leave it as written with
`#[psync::graph(off)]`, or just remove the attribute. Here is one example from the audit: a
function that borrows `&mut self` in both branches. No reordering can make that run concurrently.

## Exercises

Check each answer with `psync-expand FILE LINE`.

1. Remove `#[psync::fresh]` from `fresh_pool`. Which edges does the report show, how many
   chains, and does the region change? Why does reading through `pool` count as a write?
2. Take the two `set_account_data` calls from the `independent` section, with no hints. Predict
   the edges. Then predict them with only `#[psync::independent]` on the second call, with only
   `#[psync::speculate]`, and with both.
3. Which hint, if any, do you reach for in each case?
   1. Two `GET`s to an API that allows one request at a time.
   2. A loop that charges a card for each order, and can stop at a `?`.
   3. A loop that fills a cache with `cache.insert(k, v)` after an awaited lookup.
   4. Two queries that must see the same transaction.

<details>
<summary>Answers</summary>

1. Three edges: `n0 -> n1` and `n0 -> n2` (both read `pool`), and ``n1 -> n2 (writes `pool`)``.
   That is one chain, `n0->n1->n2`, so the region is `(unchanged)`. `pool` is a `&mut`, and
   passing a unique handle to a call may change what is behind it, so psync treats it as a write
   ([Unique handles stay ordered](./concepts.md#unique-handles-stay-ordered)).
2. With no hints there is one edge, for the two writes to `self.client`:
   ``write `self.client` `KeyBackupContent { enabled : t…` (set_account_data) vs write `self.client` `BackupDisabledContent { disabl…` (set_account_data)``.
   `independent` removes that edge, but another one takes its place:
   ``n0 -> n1 (may exit before `set_account_data` runs)``. The first call's `?` may leave, and the
   second call writes. `speculate` alone removes the exit edge but not the conflict, so the
   report shows the conflict again. Each hint answers one question. Only with both is the level
   `n0 || n1`.
3. 1. `#[psync::seq]` on the second `GET`. Nothing in the tokens says the API is limited.
   2. None. Leave it sequential, and certainly do not add `speculate`: a charge for an order
      that sequential code would never reach is not harmless. psync already refuses to prefetch
      it.
   3. `#[psync::independent]` on the loop, if a repeated lookup for a duplicate key is fine.
   4. Not `fresh`, which would give each query its own value. Without hints psync keeps the
      queries through one `&mut` transaction in order. If they go through a shared handle,
      mark the second one `#[psync::seq]`.

</details>

## What you can now decide yourself

- Whether a report's missing overlap is psync being careful or you knowing more: the edge reason
  says which.
- Which hint states your fact. A hint is about a statement; a fact about a method belongs in a
  [spec](./specs.md).
- When no hint is right, and the function should be `off`.

## Where to start reading

- Leonardo Dagum and Ramesh Menon, *OpenMP: an industry-standard API for shared-memory programming*, IEEE Computational Science and Engineering, 1998: annotations that tell a compiler what may run in parallel.
- Robert Bocchino et al., *A type and effect system for deterministic parallel Java*, OOPSLA 2009: annotations that are checked, not trusted.

Forward from DPJ, look for papers that infer its annotations: that is the line psync's inference belongs to. [The literature, mapped](../literature.md#effect-systems) places this line among the others.
