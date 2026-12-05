# Sixteen real-world shapes

`examples/graph_suite` rebuilds 16 functions from popular Rust repositories. Each one is taken from
the concurrency audit and named with its repository, file and finding id. Every I/O call is replaced
by a timer with realistic latency. For each function, the suite:

1. prints the original code and times it;
2. prints the code `#[psync::graph]` generates and times it;
3. asserts that both versions return the same result.

Both versions run on psync's executor.

## Definitions

- A **shape** is the dependency structure of a function, with its I/O replaced by timers: what
  waits for what, and for how long.
- The **patterns** P1 to P4 are the four shapes the audit found: independent awaits, an await in
  a loop, per-item chains, and a late start.
- The **speedup** is the original's time over the rewrite's. The **geometric mean** of the
  speedups is the suite's one number.
- **predicted** is psync's own forecast of the rewrite's time, from a profiled run of the
  original.

```sh
cargo run --example graph_suite --no-default-features             # everything
cargo run --example graph_suite --no-default-features -- --brief  # timings only
cargo run --example graph_suite --no-default-features -- kube     # matching examples
```

## Results

From one run (`--brief`, 2026-12-03). A second run gave 2.78×, with every speedup within 0.08×
but kube's (5.60×: its rewrite took 48.2 ms instead of 45.3 ms):

```text
pattern                                           initial    rewrite  predicted  speedup  origin
P1 independent awaits                            205.4 ms    60.1 ms    60.3 ms    3.42x  anza-xyz/agave
P1 independent awaits                            273.0 ms    60.2 ms    60.3 ms    4.53x  matrix-org/matrix-rust-sdk
P1 independent awaits                             55.2 ms    55.2 ms    55.2 ms    1.00x  loco-rs/loco
P1 independent awaits                             48.7 ms     8.1 ms     8.2 ms    5.99x  LemmyNet/lemmy
P2 await in a loop                               241.2 ms    40.3 ms    40.2 ms    5.99x  delta-io/delta-rs
P2 await in a loop                               301.4 ms    50.2 ms    50.2 ms    6.00x  apache/datafusion
P2 await in a loop                               225.5 ms   225.6 ms   225.6 ms    1.00x  LemmyNet/lemmy
P2 await in a loop (fission)                     210.7 ms    60.3 ms    60.2 ms    3.49x  jdx/mise
P2 await in a loop (while-loop fission, hinted)   270.6 ms    45.1 ms    47.9 ms    6.00x  launchbadge/sqlx
P2 await in a loop (fission)                     163.5 ms    40.1 ms    41.1 ms    4.08x  apache/iggy
P3 per-item chains                               270.7 ms    45.3 ms    49.5 ms    5.97x  kube-rs/kube
P3 per-item chains                               605.5 ms   194.5 ms   197.3 ms    3.11x  neondatabase/neon
P3 per-item chains                               349.1 ms   350.8 ms   348.2 ms    1.00x  quickwit-oss/quickwit
P4 late start                                    110.3 ms   110.3 ms   111.6 ms    1.00x  GreptimeTeam/greptimedb
P4 late start                                    200.5 ms   200.4 ms   200.5 ms    1.00x  sigp/lighthouse
P4 late start                                    176.0 ms    70.4 ms    70.5 ms    2.50x  zed-industries/zed
geometric mean speedup over 16 examples: 2.79x
```

Since 2026-11-28 a call with no verb in its name is an ordered write, not a read, so the five
functions whose helpers have such names (loco, lemmy's mentions, quickwit, greptimedb, lighthouse)
now run as written. Before, the geometric mean was 3.79×, with those helpers assumed to read.
Declaring what the helpers do (a [resource spec](../guide/specs.md) or `effects(read(..))`) brings
the speedups back, and is the next step for the suite.

The same change also hit kube and zed, by mistake, until 2026-12-03: the call that joins a
prefetched loop's items is psync's own, and having no verb, it too counted as a write to anything.
Every await after a prefetched loop waited for the whole loop. kube fell to 4.07× and zed to 1.75×,
and the mean to 2.66×. Now psync's own calls add no effect of their own (the code they run is
analysed where it is written), and both are back.

{{#include ../figures/graph-suite.svg}}

`predicted` is the rewrite's time as psync predicts it from a third, profiled run of the
original, before the rewrite runs ([Predicting the speedup](../guide/predicting.md)).

Four examples carry `speculate` hints since the [effect analysis](../safety/effects.md) landed:
matrix-rust-sdk's eight account-data PUTs, mise's content-addressed uploads, iggy's per-table
writes, and GreptimeDB's SST uploads. Without them, psync keeps those writes behind the `?`s before
them, and the four run at about 1.0×. GreptimeDB had dropped from 1.83× to 1.57× then (its two
uploads for the same `file_id` keep their order, because tokens cannot show that they write
different files), and is at 1.00× now that its verb-less helpers are ordered too.

Timings come from simulated latency, so they show the schedule psync builds, not network
behaviour. For real networks, see [kube-rs and DataFusion](./kube-datafusion.md).

## What each pattern shows

- **P1, independent awaits.** These are straight-line regions with one level. The speedup is the
  sum of the waits over the longest one.
- **P2, await in a loop.** Loop prefetch is bounded by `bound`. Three of these need fission:
  - mise dedupes blob digests before uploading;
  - iggy takes each table's batch out of a routing map before writing;
  - sqlx reserves connection slots in a `while` loop before connecting, which needs
    `#[psync::independent]`, and `#[psync::speculate]` on the connect: starting a connection
    creates a session on the server, a write, and fission has run every early return before any
    connect starts.
- **P3, per-item chains.** Each item's requests depend on each other, but items do not.
  - kube's `Discovery::run` lists API groups, then queries each queryable group.
  - neon's tenant scan runs list, then index parts, then the manifest, for each shard.
  - quickwit's delete planner is an early-`continue` guard between two awaits per split. Guard
    inversion lets the second await run ahead too.
- **P4, late start.** A request that needs little is written after a long chain. psync starts it in
  the first level:
  - GreptimeDB's upload does not need the index;
  - Lighthouse's genesis download needs only the network config;
  - Zed's database read needs nothing from S3.

## One shape in full

Here is kube's discovery loop, reduced to its dependency structure. It is the
`guarded_loop_bodies_prefetch_with_field_sensitivity` test:

```rust,ignore
impl Discovery {
    #[graph(bound = 8)]
    async fn run(mut self, all: Vec<u32>) -> Result<Self, Error> {
        self.groups.clear();
        for g in all {
            let key = g * 10;
            if self.mode.is_queryable(g) {
                let versions = io(T, if g == 99 { Err(Error("bad group")) } else { Ok(self.client + g) }).await?;
                self.groups.push((key, versions));
            }
        }
        Ok(self)
    }
}
```

Two features make this loop concurrent:

- The guard: queries run ahead only for queryable groups.
- Field sensitivity: `self.groups.push` writes `self.groups`, and the prefix reads `self.mode` and
  `self.client`. Those do not overlap.

An error on group 99 is still returned as the first failing group, in order.

## Exercises

1. A P1 region awaits three independent calls of 20, 30 and 50 ms. What does it take before and
   after the rewrite, and what is the speedup?
2. A P2 loop looks up 6 keys at 40 ms each. What does it take with the default `bound`, and with
   `bound = 4`?
3. Why does the suite report a geometric mean, not an arithmetic one?
4. Without its `speculate` hint, matrix-rust-sdk's example runs at about 1.0×. What does psync
   keep in order there, and why does the hint make that safe?

<details>
<summary>Answers</summary>

1. 100 ms before, 50 ms after (the longest wait), so 2×: the sum of the waits over the longest.
2. 240 ms sequentially. With the default of 16 all six run at once: 40 ms, 6×. With `bound = 4`
   the first four take 40 ms, then the last two another 40 ms: 80 ms, 3×.
3. Speedups are ratios. A geometric mean treats 2× faster and 2× slower as cancelling out, and
   is not dominated by one large ratio the way an arithmetic mean is.
4. The PUTs go to distinct event types, so they do not conflict with each other. But each PUT
   writes, and each one comes after a `?` that may leave. psync does not start a write
   before an earlier statement that may exit, so the eight PUTs stay one after another. The PUTs
   set account data to fixed values, so doing one that sequential code would have skipped after
   an error is harmless. That is what `speculate` says.

</details>

## What you can now decide yourself

- What a shape of your own will gain: the pattern it matches, and its waits, give the speedup
  before you annotate it.
- Why a shape gains nothing: its helpers' names have no verb, so psync orders them, until a spec
  or `effects(..)` says what they do.
- Whether psync's prediction can be trusted for a shape: here it is within 1% of the measured
  rewrite.

## Where to start reading

- Ellen Arteca, Frank Tip and Max Schäfer, *Enabling additional parallelism in asynchronous JavaScript applications*, ECOOP 2021: the baseline these shapes are scheduled against.
- Simon Marlow, Louis Brandy, Jonathan Coens and Jon Purdy, *There is no fork: an abstraction for efficient, concurrent, and concise data access*, ICFP 2014: the same shapes, in Haskell.
- Todd Mytkowicz, Amer Diwan, Matthias Hauswirth and Peter Sweeney, *Producing wrong data without doing anything obviously wrong!*, ASPLOS 2009: why the measurement setup is written down.

Forward from ReSynchronizer, any later tool should be measured on the same 16 shapes. [The literature, mapped](../literature.md#rewriting-client-code-for-io) places this line among the others.
