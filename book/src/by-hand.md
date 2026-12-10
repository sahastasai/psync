# Project: concurrency by hand

Before letting a macro rewrite your code, do the rewrite yourself once. This chapter builds a small
program three ways:

1. as written, one `await` after another;
2. concurrently, by hand, with nothing but `std`;
3. with `#[psync::graph]`, which writes version 2 for you.

You will need no compiler knowledge. By the end you will know what psync generates, why it is
safe, and how to read the graph it prints. The whole program is
[`examples/by_hand.rs`](https://github.com/sahastasai/psync/blob/main/examples/by_hand.rs)
in the repository. Run it as you read:

```sh
cargo run --example by_hand --no-default-features
```

## A future is a value you poll

An `async fn` does not run when you call it. It returns a *future*: a value with one method,
`poll`. Each `poll` runs the function until it reaches an `.await` on something that is not ready
yet. Then `poll` returns `Poll::Pending`, and the future remembers where it stopped. Polled again
later, it carries on from there. When the function returns, `poll` returns `Poll::Ready(value)`.

Who calls `poll`? An *executor*. Here is a complete one, in ten lines:

```rust,ignore
struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Arc::new(Unpark(thread::current())).into();
    let mut cx = Context::from_waker(&waker);
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
        thread::park();
    }
}
```

`block_on` polls the future. If the future is not ready, the thread sleeps (`park`) until someone
calls the *waker* it handed over in the `Context`. The waker unparks the thread, and the loop
polls again.

The other half is a future that is actually waiting for something. Real programs wait for the
network. Ours waits for a timer: a helper thread sleeps, then calls the waker, as a network driver
would when a reply arrives.

```rust,ignore
async fn sleep_ms(ms: u64) {
    let mut deadline = None;
    poll_fn(|cx| {
        let at = *deadline.get_or_insert_with(|| {
            let waker = cx.waker().clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(ms));
                waker.wake();
            });
            Instant::now() + Duration::from_millis(ms)
        });
        if Instant::now() >= at { Poll::Ready(()) } else { Poll::Pending }
    })
    .await
}
```

`poll_fn` turns a closure into a future: each `poll` calls the closure. This one starts the timer
on its first poll and is ready once the deadline has passed.

That is a whole async runtime. Tokio and embassy do the same with better timers and many tasks.

## Version 1: as written

The program is a client for a remote API. Each call takes 100 ms:

```rust,ignore
#[psync::graph(off)]
async fn profile_page_sequential(api: &Api, user_id: u64) -> Result<Page, Error> {
    let user = api.user(user_id).await?;
    let posts = api.posts(user_id).await?;
    let avatar = api.avatar(&user.avatar_url).await?;
    let friends = api.friends(user_id).await?;
    Ok(Page { user, posts, avatar, friends })
}
```

(`#[psync::graph(off)]` leaves the function exactly as written. It is here so the file can
hold all three versions.)

Each `.await` waits for its call to finish before the next line starts, so the function takes
four round trips: about **400 ms**. Yet only one line needs an earlier one. `avatar` reads
`user.avatar_url`, so it must wait for `user`. `posts` and `friends` need only `user_id`, which
we had from the start.

## Drawing the graph

Write each statement as a box, and draw an arrow from a statement to every later statement that
reads what it wrote:

<figure class="psync-figure">
<svg viewBox="0 0 520 170" role="img" aria-label="Dependence graph: user to avatar; posts and friends stand alone" style="max-width:520px;width:100%;font-family:var(--mono-font,monospace);font-size:14px">
  <defs><marker id="bh-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0,0 L10,5 L0,10 z" fill="currentColor"/></marker></defs>
  <g fill="none" stroke="currentColor" stroke-width="1.5">
    <rect x="10" y="20" width="150" height="40" rx="6"/>
    <rect x="10" y="110" width="150" height="40" rx="6"/>
    <rect x="185" y="20" width="150" height="40" rx="6"/>
    <rect x="360" y="20" width="150" height="40" rx="6"/>
    <line x1="85" y1="60" x2="85" y2="108" marker-end="url(#bh-arrow)"/>
  </g>
  <g fill="currentColor" text-anchor="middle">
    <text x="85" y="45">n0: user</text>
    <text x="85" y="135">n2: avatar</text>
    <text x="260" y="45">n1: posts</text>
    <text x="435" y="45">n3: friends</text>
    <text x="95" y="90" text-anchor="start" font-size="12">reads user</text>
  </g>
</svg>
<figcaption>The dependence graph of <code>profile_page</code>. One arrow: <code>avatar</code> reads <code>user</code>.</figcaption>
</figure>

Every path through the graph is a *chain*: statements that must run in order. There are three
chains, `user → avatar`, `posts` and `friends`, and nothing connects them. Run the three chains at
the same time and the function takes as long as the longest chain: two round trips, about
**200 ms**.

## Version 2: by hand

First, the chains. An `async` block is a future too, and like an `async fn` it does nothing until
it is polled. So writing the chains down does not start anything yet:

```rust,ignore
let chain0 = async {
    let user = api.user(user_id).await?;
    let avatar = api.avatar(&user.avatar_url).await?;
    Ok::<_, Error>((user, avatar))
};
let chain1 = async { api.posts(user_id).await };
let chain2 = async { api.friends(user_id).await };
```

The `?` inside an `async` block returns from the *block*, not from the function. So an error in
`chain0` stops `chain0` and becomes its output. The other chains carry on.

Next, the *join*: one future that polls all three chains, keeps each output as it arrives, and is
ready when all three are.

```rust,ignore
let (mut f0, mut f1, mut f2) = (pin!(chain0), pin!(chain1), pin!(chain2));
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
```

The first poll of the join starts all three chains: each runs until its first `.await` and starts
its timer. All three timers now run at once. Each timer wakes the same task when it fires, the
join is polled again, and it polls the chains that have not finished.

Notice what this needs: no threads for the chains, no `Send`, no `'static`, no `spawn`. The chains
borrow `api` and `user_id` from the function, and that is fine, because they all live inside the
function's own future. That is why psync works on any executor, including on a microcontroller.

Last, put the results back together. The original function returned the *first* error in source
order: if `api.user` failed, it never even called `api.posts`. The concurrent version may see
several errors at once, so it raises them in the original order:

```rust,ignore
let (user, avatar) = out0.expect("joined")?;
let posts = out1.expect("joined")?;
let friends = out2.expect("joined")?;
Ok(Page { user, posts, avatar, friends })
```

`user`'s error is on the first line, so it wins over `posts`'s on the second, as before.

> **One thing did change.** If `api.user` fails, version 1 never calls `api.posts`. Version 2 has
> already sent it. For a read that is harmless. For a write, such as "charge the card", it is not,
> and psync must not move it ahead of a check it used to wait for.
> [Early exits and errors](./guide/exits.md) and [Side effects](./safety/effects.md) explain how
> psync decides, and how you tell it.

## Version 3: the macro

Now put the attribute on the original function, and ask it to explain itself:

```rust,ignore
#[psync::graph(effects(read(user, posts, avatar, friends)), explain)]
async fn profile_page(api: &Api, user_id: u64) -> Result<Page, Error> {
    let user = api.user(user_id).await?;
    let posts = api.posts(user_id).await?;
    let avatar = api.avatar(&user.avatar_url).await?;
    let friends = api.friends(user_id).await?;
    Ok(Page { user, posts, avatar, friends })
}
```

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

Read it against your drawing:

- `n0` … `n3` are the statements, in source order. `?` marks an early exit and `[await]` an
  await.
- `n0 -> n2 (reads `user`)` is the arrow you drew.
- `level 0: …` is the schedule. `->` joins the statements of one chain, and `||` separates chains
  that run at the same time: your `chain0`, `chain1` and `chain2`.
- `{read `api` …}` is what each call does to the outside world. psync knows many library calls
  (`reqwest`, `tokio::fs`, `std::process`, …) and what they touch. Your `Api` methods are not
  among them, and their names do not say (`user`, not `get_user`). So
  `effects(read(user, posts, avatar, friends))` in the attribute declares that they only read.
  Without it, psync would treat each as a write to anything, keep all four in order, and the
  function would take 400 ms again. If `api.posts` really wrote something that `api.user` read,
  the declaration would be wrong, and so would the schedule. [Resource specs](./guide/specs.md)
  shows the other ways to say what a call does.
- The last line is psync being honest about the one thing it cannot check: other programs using
  the same API at the same time ([The shared world](./safety/shared-world.md)).

[Generated code](./internals/codegen.md) shows the code behind this report, and it is version 2:
an `async` block per chain, a `poll_fn` join, and the errors re-raised in source order. The only
differences are names and bookkeeping (it also handles `return`, `break` and `continue` in a
chain).

## Run it

```text
sequential    401 ms
by hand       200 ms
psync         200 ms
all three pages are equal
```

Same pages, half the time, and the third version is the code you started with.

## Quiz

```quiz
? You call `profile_page(&api, 7)` and drop the result without awaiting it. How many requests reach the server?
+ None
- One, `api.user`
- All four, concurrently
> Calling an `async fn` only builds a future. Nothing runs until something polls it.

? A future's `poll` returns `Poll::Pending`. What has it promised?
- To be ready on the next poll
+ To make sure its waker is called when polling it again is worth it
- To block the thread until it is ready
> `Pending` hands the job back to the executor. The future (or what it waits on) keeps the waker and calls it when there is progress to make; `block_on` parks until then.

? Which statements of `profile_page` share a chain?
+ `user` and `avatar`
- `user` and `posts`
- `posts` and `friends`
- All four
> `avatar` reads `user.avatar_url`. Nothing else reads anything an earlier statement wrote.

? Both `api.user` and `api.posts` fail. The posts error arrives first. Which error does the by-hand version return?
+ The user error
- The posts error
- Whichever arrived first, so it varies
> Errors are re-raised in source order, so the result does not depend on timing and matches the sequential version.

? Why can the chains borrow `api` without `Arc` or `'static`?
- psync clones `api` into each chain
+ The chains are polled inside the function's own future, on the same task, so the borrow outlives them
- `Api` is `Copy`
> Nothing is spawned. The join is an ordinary future that lives in the function's frame, so normal borrowing works. This is why psync runs on any executor.
```

## Exercises

1. Change `friends` to `api.friends(user.id)`, after giving `User` an `id` field. Draw the new
   graph. How long does the function take now? What does `explain` print?
2. Swap the first two lines of `profile_page`. Does the schedule change? Does the result?
3. In version 2, delete the `out0.is_none() &&` test, so the join polls `chain0` again after it
   finished. What happens, and why does Rust allow you to write it?
4. Make `api.posts` return an error and `api.user` too. Which error does each version return?
   Why must version 2 not simply return the first error that *arrives*?
5. Our `sleep_ms` spawns a thread per call. Why would a real runtime not do that, and why does it
   not matter for what this chapter measures?

<details>
<summary>Answers</summary>

1. Now `friends` reads `user` too, so the graph has two arrows out of `n0`. `user` cannot sit in
   two chains, so psync splits the work into two *levels*: `user` and `posts` first, then
   `avatar` and `friends`. Still two round trips, about 200 ms:

   ```text
       n0 -> n2 (reads `user`)
       n0 -> n3 (reads `user`)
       level 0: n0 || n1
       level 1: n2 || n3
   ```

   [Basic concepts](./guide/concepts.md) explains levels, and when they cost time.
2. No and no. The graph has the same arrow, so the chains are the same. psync numbers statements
   in source order, so the names change: `level 0: n0 || n1->n2 || n3`.
3. Polling a future after it returned `Ready` is a logic error. An `async` block panics with
   ``"`async fn` resumed after completion"``. The compiler allows the call because `poll` is an
   ordinary method; the "never poll again" rule is part of the `Future` contract, not of the type
   system. psync's join keeps a `MaybeDone` per chain for exactly this reason.
4. Both return `user`'s error. Version 1 stops at the first line. Version 2 gets both errors, but
   raises them in source order. Returning whichever arrived first would make the result depend on
   the network's timing: a different error on each run.
5. Threads cost memory and a system call each; a real timer keeps one sorted queue of deadlines
   (see `examples/graph_suite/runtime.rs`). Here we measure how many round trips the function
   waits for, and a sleeping thread waits exactly as long as a queued deadline.

</details>

## What you can now decide yourself

- Whether two awaits may overlap: draw the graph, and look for a path between them.
- What psync's generated code does: it is version 2, written for you, with exits replayed in
  program order.
- When a hand-written `join!` is still the better choice: when you know something about the
  calls that the code does not show, and do not want to declare it.

## Where to start reading

- Jeanne Ferrante, Karl Ottenstein and Joe Warren, *The program dependence graph and its use in optimization*, ACM TOPLAS, 1987: the graph you drew, as a compiler builds it.
- R. L. Graham, *Bounds for certain multiprocessing anomalies*, Bell System Technical Journal, 1966: list scheduling, and why a greedy schedule is within a factor of the best.
- Cui-Qing Yang and Barton Miller, *Critical path analysis for the execution of parallel and distributed programs*, ICDCS 1988: the critical path that bounds your speedup.

Backward from the PDG paper to Kuck's dependence tests; forward, citations of Yang and Miller that mention *what-if* lead to performance prediction. [The literature, mapped](literature.md#dependence-and-traces) places this line among the others.
