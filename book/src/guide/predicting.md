# Predicting the speedup

[Comparing builds](./comparing.md) measures what psync did. `psync-predict` tells you what it
would do, before you annotate anything, from one run of the code as it is. You give it the
function and a trace of that run: the source line of each call, and how long it took. It replays
psync's schedule over those costs.

```sh
cargo run -p psync-graph --features cli --bin psync-predict -- src/profile.rs 3 run.trace
```

## An example

Take `profile_page` from the introduction, and one measured run of it, in milliseconds:

```rust,ignore
#[psync::graph]
async fn profile_page(api: &Api, user_id: u64) -> Result<Page, Error> {
    let user = api.user(user_id).await?;
    let posts = api.posts(user_id).await?;
    let avatar = api.avatar(&user.avatar_url).await?;
    let friends = api.friends(user_id).await?;
    Ok(Page { user, posts, avatar, friends })
}
```

```text
# one sequential run, in ms: LINE COST
3 40
4 120
5 60
6 80
```

```text
profile_page: 300 as measured, 120 predicted with psync
speedup: 2.50x
  region: 300 -> 120
    level 0: 120, set by n1 (line 4)
```

psync runs `user` then `avatar` (100 ms) next to `posts` (120 ms) and `friends` (80 ms). The level
takes as long as its slowest chain, `posts` on line 4: that is the **critical path**. Making `user`
or `avatar` faster would not help. Making `posts` faster would, down to 100 ms.

## How the prediction works

The trace is of the code as written, so the calls in it are the ones that run took: a call on a
branch that was not taken has no line in the trace. The prediction is for **that path**. Run it on
one trace per path you care about, for example a cache hit and a cache miss.

- **A region** costs, per level, its slowest chain, where a chain costs the sum of its calls.
  Levels run one after another.
- **A prefetched loop** first runs the prefix of every item, at most `bound` at once, each
  starting as soon as a slot frees. The rest of each body then runs in order.
- **Everything else**, such as calls before a lock or outside any region, costs what it cost.

This is psync's schedule, not an ideal one. A level waits for all of its chains
([Levels](../internals/schedule.md#levels)), and the prediction does too.

## Checked against measurement

`tests/predict.rs` checks every prediction against the rewritten function's measured time. Each
test function has two copies, one `#[graph(off)]` and one `#[graph]`. A traced timer records the
line it is called from. The sequential copy's trace predicts the other copy's time, and the test
measures it:

| Function | Sequential | Predicted | Measured |
|---|---|---|---|
| a tree of four calls (one waits for two) | 70 | 40 | 40 |
| two chains whose edges cross | 80 | 60 | 60 |
| a guarded call, branch taken | 70 | 40 | 40 |
| the same, branch not taken | 30 | 20 | 20 |
| a loop of 6 items, `bound = 3` | 96 | 33 | 33 |
| the same loop, `bound = 16` | 96 | 31 | 31 |

Time there is counted in executor rounds, and a simulated call is ready a fixed number of rounds
after it starts, as a timer would be. (An earlier version of the test counted each call's own
polls. That made calls in a bounded join look faster than they are, because the join polls some
futures more than once per round.)

## Getting a trace

Any timing source works, as long as it gives the line of each call and its cost in one unit. With
`tracing`, a span created at the call site records that line in its metadata:

```rust,ignore
let posts = api.posts(user_id).instrument(tracing::info_span!("posts")).await?;
```

A subscriber layer that prints each span's `metadata().line()` and its duration on close gives
the trace. Spans inside the callee (`#[instrument]` on `posts`) record the callee's line instead,
which is not what the prediction needs.

## Limits

- A statement is costed by the calls on its own first line. A call written on a later line of
  the same statement (a long argument list split over lines) is counted outside it, as if it ran
  sequentially.
- A loop's iterations are told apart by its prefix's first line, so a prefix must start with a
  traced call.
- The prediction counts waiting only. With everything arriving at once, CPU work after the waits
  can become the bottleneck ([Patterns and pitfalls](./patterns.md#overlap-moves-the-bottleneck-to-the-cpu)),
  and servers may slow down under the extra load.
