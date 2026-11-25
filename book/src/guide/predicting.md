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

The same file checks `profile` too. A `#[graph(profile)]` copy of each function reports exactly
the trace the timer recorded, so its trace predicts the same time.

Time there is counted in executor rounds, and a simulated call is ready a fixed number of rounds
after it starts, as a timer would be. (An earlier version of the test counted each call's own
polls. That made calls in a bounded join look faster than they are, because the join polls some
futures more than once per round.)

## Getting a trace

Add `profile` to the attribute, install a clock and a sink, and run the program once:

```rust,ignore
#[psync::graph(profile)]
async fn profile_page(api: &Api, user_id: u64) -> Result<Page, Error> { /* as before */ }

fn main() {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    psync::profile::install(
        || START.get_or_init(std::time::Instant::now).elapsed().as_micros() as u64,
        |line, cost| eprintln!("{line} {cost}"),
    );
    // ... run the program
}
```

`profile` compiles the function as written, like `off`. Every statement that awaits reports its
line and how long it took to the sink, which here prints one trace line to stderr, in
microseconds. A statement that awaits inside a nested block, such as the `if` of a guarded call,
is timed once, by the innermost statement. Async blocks and closures inside the function are
separate futures and are not timed. With no clock installed, `profile` reports nothing, so
`psync` needs no `std` for it.

Any other timing source works too, as long as it gives the line of each statement and its cost in
one unit. Spans inside a callee (`#[instrument]` on `posts`) record the callee's line, though,
which is not what the prediction needs.

## On the graph suite

[`graph_suite`](../case-studies/graph-suite.md) runs every example a third time, profiled, and
prints the prediction next to the measured rewrite, in its `predicted` column. Its timers are real,
so this checks the prediction against wall-clock time. All 16 predictions are within 0.3 ms of the
measured rewrite, for runs of 8 to 191 ms.

Getting there took three fixes, each found by a miss:

- **A sample can sit inside its node.** In matrix-rust-sdk, the node is an `if let` on line 75
  and the profiled call is on line 76. Matching by first line found no node, so the prediction
  counted that call as sequential (90 ms predicted, 60 ms measured). Nodes now carry their last
  line too, and a sample belongs to the node whose lines contain it.
- **A prefix may start without awaiting.** In delta-rs, the prefix is a `format!` and then a
  request. Only the request is profiled, so splitting items at the prefix's first line found
  none. Items now start wherever the prefix starts again.
- **An inner loop runs once per outer item.** In neon, the five downloads of each shard were
  pooled into one bounded run of twenty, which predicted 171 ms against 191 ms. A sample outside
  the loop now ends a run of it.

A fourth miss was in psync's report itself. In quickwit, a guarded call hoisted into a loop's
prefix was reported on the guard's line only, so its time could not be found. The node now spans
the statements it took.

## Limits

- A statement left by `?`, `return` or `break` reports nothing under `profile`. Trace a run
  without an early exit, or expect the prediction to miss that statement's time.
- A statement in a region is matched by the lines it spans. Within a prefetched loop, items are
  told apart by where the prefix starts again, so a prefix must await before the rest of the body
  does.
- The prediction counts waiting only. With everything arriving at once, CPU work after the waits
  can become the bottleneck ([Patterns and pitfalls](./patterns.md#overlap-moves-the-bottleneck-to-the-cpu)),
  and servers may slow down under the extra load.

## Exercises

1. In the `profile_page` trace, `avatar` takes 90 ms instead of 60. What does `psync-predict`
   print for the level, and which line sets it?
2. A loop of 8 items has a prefix of one request of 40 ms, and a body after it of 5 ms per
   item. Predict its time with `bound = 4` and with `bound = 16`.
3. You trace a run in which `fetch()?` fails on its first item and the function returns early.
   What is wrong with predicting from that trace?

<details>
<summary>Answers</summary>

1. `user` then `avatar` is now 40 + 90 = 130 ms, more than `posts` (120 ms):
   `level 0: 130, set by n0 (line 3) -> n2 (line 5)`, and 130 predicted against 330 measured.
   Speeding up `posts` no longer helps at all.
2. With `bound = 4`, the prefixes run in two rounds of four: 80 ms, then the bodies in order,
   8 × 5 = 40 ms: 120 ms, against 8 × 45 = 360 ms sequentially. With `bound = 16`, all eight
   prefixes run at once: 40 + 40 = 80 ms.
3. The trace has the path the run took: one request and an exit, not the loop. The `?` also left
   its statement before `profile` reported it, so even that request's time is missing. Trace a
   run that takes the path you want predicted.

</details>
