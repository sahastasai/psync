# Reading the report

psync can show you its graph in two forms. `explain` prints text at compile time. `psync-expand`
prints JSON, together with the generated code. Both come from the same `Report`.

## Definitions

- The **report** is what psync found for one function: its regions, their nodes, edges, chains
  and levels, the loops it considered, the statements it kept in place, and where it relies on a
  premise such as P11a.
- `explain` prints the report as text when the function compiles. `psync-expand` prints it as
  JSON, with the generated code.
- A region marked **(unchanged)** has no level with two chains: psync left its order alone.

## `explain`

```rust,ignore
#[psync::graph(effects(read(user, posts, avatar, friends)), explain)]
async fn profile_page(api: &Api, user_id: u64) -> Result<Page, Error> { /* ... */ }
```

The report is printed to stderr while the crate compiles. With Cargo, you see it when the
annotated crate is rebuilt:

```text
psync::graph `profile_page`:
  region 0:
    n0: user = user()? [await] {read `api` `user_id` (user; spec: `effects(..)` in the attribute)}
    n1: posts = posts()? [await] {read `api` `user_id` (posts; spec: `effects(..)` in the attribute)}
    n2: avatar = avatar()? [await] {read `api` `user . avatar_url` (avatar; spec: `effects(..)` in the attribute)}
    n3: friends = friends()? [await] {read `api` `user_id` (friends; spec: `effects(..)` in the attribute)}
    n0 -> n2 (reads `user`)
    level 0: n0->n2 || n1 || n3
    relies on P11a for `api`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
```

Line by line:

- **`region N`** is one run of nodes between barriers. Only regions with two or more awaits are
  analyzed and listed. `(unchanged)` means nothing overlapped, so the region is emitted as written.
- **`nK: label`** is one node. A binding shows `names = callee()`. A computed value shows its
  first characters. `?` marks a node that can exit early, and `[await]` marks one that awaits.
  A node with side effects outside the program ends with them in braces:
  `{read service "user" (fetch)}` is a read, by the call `fetch`, of the service named by the
  string `"user"`. `{write file "cfg.toml" (fs::write)}` writes that file. The rules that produce
  these are in [Side effects](../safety/effects.md).
  After the callee name comes where the claim came from, when it was not inferred from the call
  itself: ``spec: `effects(..)` in the attribute`` here, or a [resource spec](./specs.md).
- **`nA -> nB (reason)`**: `nB` waits for `nA`. The reasons are listed in
  [Basic concepts](./concepts.md#nodes-and-edges).
- **`unclassified (..): names`** lists the awaited calls that nothing describes: no spec, no
  shipped rule, no compiler fact and no verb in the name (`user`, not `get_user`). psync takes
  each as an ordered write to anything, so it keeps its place relative to every other effect.
  If a call in the list only reads, say so: `effects(read(user))` on the function, a
  [resource spec](./specs.md), or `cargo psync check`, which reads the compiled callee. Until
  2026-11-28 psync assumed such calls read, which a call that really writes made wrong.
- **`level L: chain || chain`** lists chains (`n0->n2`) that run concurrently in level `L`.
- **`relies on P11a for `api``** names the one premise psync cannot check from your code: no
  other program depends on the order of these calls. [The shared world](../safety/shared-world.md)
  explains it, and how `snapshot(..)` or `consistency = strict` remove the reliance.
- **`loop `for x in xs`: prefetch [labels], N at a time`** names a rewritten loop. A loop that was
  left alone shows the reason instead.
- **`barrier: line L: `stmt`: reason`** is an await-containing statement kept in place, or a
  clock read (`Instant::now()`, `t.elapsed()`), which awaits nothing but splits the awaits around
  it into two regions. Other barriers without an await (a `#[psync::fresh]` binding, a nested
  item) are not listed. A prefetched loop that ends the function is listed as a loop, not as a
  barrier. Line numbers are only known under `psync-expand`. Inside the proc macro they show as
  `0`.

Hoisted values appear under generated names: `__psync_hN` for an operand, `__psync_sN` for a
scrutinee, `__psync_gN` for a guarded branch, `__psync_tN` for a block's tail.

## Worked example: a false edge

A report is most useful when it shows an edge you did not expect. Take:

```rust,ignore
#[psync::graph(explain)]
async fn report(db: &Db, cache: &Cache) -> Result<Report, Error> {
    let view = db.create_view("sales").await?;
    let totals = db.get_totals("sales").await?;
    let hits = cache.lookup("sales").await;
    Ok(Report::new(view, totals, hits))
}
```

```text
  region 0:
    n0: view = create_view()? [await] {write `db` "sales" (create_view)}
    n1: totals = get_totals()? [await] {read `db` "sales" (get_totals)}
    n2: hits = lookup() [await] {read `cache` "sales" (lookup)}
    n0 -> n1 (write `db` "sales" (create_view) vs read `db` "sales" (get_totals))
    level 0: n0->n1 || n2
```

Read it from the bottom. One level, two chains: `create_view` then `get_totals` in order, and
`lookup` beside them. Why must `get_totals` wait? The edge says: psync took `create_view` for a
write (`create` is a write verb) on the receiver `db`, with the target `"sales"`, and `get_totals`
reads the same thing.

Is that true? It depends on your `Db`. If `create_view` only builds a query plan in memory, the
edge is false, and you can say so for this one name:

```rust,ignore
#[psync::graph(explain, effects(read(create_view)))]
```

```text
  region 0:
    n0: view = create_view()? [await] {read `db` "sales" (create_view)}
    n1: totals = get_totals()? [await] {read `db` "sales" (get_totals)}
    n2: hits = lookup() [await] {read `cache` "sales" (lookup)}
    level 0: n0 || n1 || n2
```

All three requests now start together. If `create_view` really does create a view on the server,
the first report was right, and changing it would let `get_totals` read before the view exists.
Before overriding a name, check what the callee does: [`cargo psync check`](../safety/check.md)
reads its body and tells you.

## `psync-expand`

`psync-expand` runs the same transformation on any function in any file, without changing the
file:

```sh
cargo run -p psync-graph --features cli --bin psync-expand -- src/discovery.rs 115 8
```

The arguments are the file, a line inside the function, and an optional bound (default 16). It picks
the innermost function containing the line. Free functions, `impl` methods and trait methods with
default bodies all work. The output is one JSON object:

```json
{
  "function": "profile_page",
  "start_line": 1,
  "end_line": 7,
  "bound": 16,
  "changed": true,
  "explain": "  region 0:\n    n0: user = user()? [await] {read `api` `user_id` (user)}\n ...",
  "report": {
    "regions": [
      {
        "nodes": [
          { "label": "user = user()?", "awaits": true, "blocks": false, "effect": false,
            "effects": ["read `api` `user_id` (user)"], "exits": true, "line": 3,
            "end_line": 3, "speculate": false },
          ...
        ],
        "edges": [[0, 2, "reads `user`"]],
        "chains": [[0, 2], [1], [3]],
        "levels": [[0, 1, 2]],
        "unclassified": [],
        "changed": true
      }
    ],
    "loops": [],
    "barriers": []
  },
  "expanded": "async fn profile_page(api: &Api, user_id: u64) -> Result<Page, Error> { ... }"
}
```

- `levels` holds indices into `chains`, and `chains` holds indices into `nodes`.
- `effect: true` marks an ordinary statement. Effects keep their order with each other.
- `loops[]` entries have `label`, `prefetched` (labels of the prefix nodes), `bound`, `changed`,
  `reason`, `line` and `end_line`.
- `expanded` is the pretty-printed generated function.

Pipe it through `jq` to get one part out:

```sh
psync-expand file.rs 42 | jq -r .explain
psync-expand file.rs 42 | jq -r .expanded
```

`psync-expand` was how the 90 audit findings were checked. It ran on each finding's function at the
pinned commit, and the script confirmed that the concurrent region or prefetched loop fell inside the
finding's source lines.

## Exercises

1. Here is a function and its report:

   ```rust,ignore
   #[psync::graph(explain)]
   async fn digest(api: &Api, ids: &[u64]) -> u64 {
       let mut seen = 0;
       let first = api.fetch(ids[0]).await;
       seen += first.len();
       let second = api.fetch(ids[1]).await;
       let rank = api.rank(first.score + second.score).await;
       seen + rank
   }
   ```

   ```text
     region 0:
       n0: seen = 0
       n1: first = fetch() [await] {read `api` `ids [0]` (fetch)}
       n2: seen += first . len () ;
       n3: second = fetch() [await] {read `api` `ids [1]` (fetch)}
       n4: rank = rank() [await] {write unknown (rank)}
       n0 -> n2 (reads `seen`)
       n1 -> n2 (reads `first`)
       n1 -> n4 (reads `first`)
       n3 -> n4 (reads `second`)
       level 0: n0
       level 1: n1 || n3
       level 2: n2
       level 3: n4
       relies on P11a for `api`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
     unclassified (ordered writes to anything): rank
   ```

   1. Which requests are in flight together?
   2. `n1 -> n2` is the only edge into `n2` from an await. Why is `n1->n2` not a chain?
   3. Why does `rank` appear under `unclassified`, but `fetch` does not?
   4. What are `chains` and `levels` in this function's JSON report?
2. In the false-edge example, change the second call to `db.get_totals("orders")`. What happens
   to the edge, and why?
3. In the same example, rename `cache.lookup` to `cache.refresh`. The level does not change. What
   else changes in the report, and what should you do about it?
4. Remove `effects(read(user, posts, avatar, friends))` from `profile_page`. How many levels are
   there, and what does the `unclassified` line say?

<details>
<summary>Answers</summary>

1. 1. `first` and `second`, in level 1. `seen = 0` never waits, so it runs first, alone, in
      level 0. `rank` comes later, in level 3.
   2. A chain needs an edge from a node with exactly one successor, and `n1` has two (`n2` and
      `n4`). Neither edge fuses. Both could run after level 1, but `n2` never waits, so it runs
      alone first (level 2), then `n4` (level 3).
   3. `fetch` is a read verb, so it gets an effect: a read of `api` with the target `ids [0]`.
      `rank` says nothing about what it does, so psync takes it as an ordered write to anything
      and lists it so that you can declare what it really does. Here that costs nothing: `rank`
      already waits for both requests.
   4. `"chains": [[0], [1], [2], [3], [4]]`, one chain per node, and
      `"levels": [[0], [1, 3], [2], [4]]`, indices into `chains`.
2. The edge disappears, and the level becomes `n0 || n1 || n2`. The write is now to `db`
   `"sales"` and the read to `db` `"orders"`. Two different literal targets in the same domain
   are taken to be different things ([Side effects](../safety/effects.md)).
3. The level *does* change, so the question's premise no longer holds. Since psync stopped
   assuming that unknown calls read, the report shows
   ``n2: hits = refresh() [await] {write unknown (refresh)}``, two new edges
   (`n0 -> n2` and `n1 -> n2`, each "vs write unknown (refresh)"), three levels, and
   `refresh` under `unclassified`. `refresh` is not a read verb, and it is not in psync's list of
   write names either, so psync orders it against everything. If it rebuilds the cache on the
   server, that is right, and you can say so precisely with `effects(write(refresh))`: the
   effect becomes ``{write `cache` "sales" (refresh)}``. It still waits for both `?`s, now for
   another reason (``n0 -> n2 (may exit before `refresh` runs)``): a write may not start before
   an earlier statement that may exit. If a refresh that sequential code would have skipped is
   harmless, `#[psync::speculate]` on it lets it overlap. If `refresh` only reads,
   `effects(read(refresh))` restores the original level.
4. Four levels, and the region is `(unchanged)`. Every call becomes ``{write unknown (user)}``,
   two unknown writes always conflict, and the line reads
   `unclassified (ordered writes to anything): user, posts, avatar, friends`. The names `user`
   and `posts` say nothing, so psync does not guess; the declaration is what made the four
   requests overlap.

</details>

## What you can now decide yourself

- From one report: what runs beside what, and the reason for every wait.
- Whether an edge is real or false, and so whether a hint or a spec would remove it.
- What the generated code does, by reading `psync-expand`'s output next to the report.

## Where to start reading

- Jeanne Ferrante, Karl Ottenstein and Joe Warren, *The program dependence graph and its use in optimization*, ACM TOPLAS, 1987: the graph a report prints.
- Cui-Qing Yang and Barton Miller, *Critical path analysis for the execution of parallel and distributed programs*, ICDCS 1988: which chain bounds the region.

Forward from Ferrante, Ottenstein and Warren, look for papers that *visualise* or *explain* dependence graphs to programmers. [The literature, mapped](../literature.md#dependence-and-traces) places this line among the others.
