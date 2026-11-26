# What psync promises, and what it proves

Before any machinery, here is the promise, in one sentence:

> **Your function, rewritten by psync, returns what the function you wrote returns, and leaves the
> world (files, services, keys) as it would have.** It just waits less.

This page shows what stands behind that sentence. Read it now for the shape. The
[full walk through every theorem](./safety/certificates.md) comes at the end of the book, once you
have seen the code each one is about.

## A function to keep in mind

```rust,ignore
#[psync::graph]
async fn profile_page(db: &Db, cache: &Cache, id: u64) -> Result<Page, Error> {
    let user = db.user(id).await?;               // 60 ms
    let posts = db.posts(user.id).await?;        // 125 ms
    let avatar = cache.avatar(user.id).await?;   // 22 ms, or a fetch on a miss
    Ok(Page { user, posts, avatar })
}
```

psync sees that `posts` and `avatar` both need only `user`, and touch different things, so it runs
them side by side. The question this page answers: **how do we know that was allowed?**

## Five layers

![The five layers of psync's proofs: the world, places and real APIs, the checker, certificates, and the promise.](./images/proofs.svg)

Read the picture from the bottom up. Each layer is a set of [Lean](./foundations/proofs.md)
theorems (machine-checked proofs) that stands on the one below.

1. **The world** (`verify/World.lean`, `Schedule.lean`). If two operations touch different places,
   doing them in either order ends the same way. So a whole group of such operations, a *level*,
   can run at once, in any interleaving. The theorem is `levels_correct`: *any run of a schedule
   of levels equals running everything in order.*
2. **Places and real APIs** (`Footprint.lean`, `Specs.lean`). A *place* is a name for what an
   operation touches: `w/fs/t/out/a` is the file `out/a`. These theorems show that "do these two
   places overlap?" is computed right (`out` contains `out/a`; `out/a` and `out/b` are apart), and
   that real interfaces behave like the model: `httpSpec_sound` says a GET and a PUT on paths
   that are apart really do commute, *whatever the server does on POST*.
3. **The checker** (`Cert.lean`). `check` is a small program that reads a plan and says yes or no.
   `check_sound` proves: **if `check` says yes, every run of the plan ends exactly as the program
   run in order does.** And it is not a rubber stamp: `profilePageWrong_rejected` shows it saying
   no to a plan that runs a write beside a read of the same thing.
4. **Certificates** (`Certs.lean`). For each real function in psync's examples and tests, the
   macro writes down its plan and the places each statement touches, and Lean runs `check` on it.
   There are 45 today, one theorem each. A wrong plan would fail to build.
5. **The promise** follows from 1 to 4 for every certified function.

## The one thing that is assumed

`check_sound` has a hypothesis, `hind`: *the places in the certificate are the places the code
really touches.* If psync's effect analysis missed a write, the certificate would describe a
different function, and the proof would be about that one.

This is the honest gap, and it is said here on page one rather than hidden at the end. Today it
is narrowed three ways, and the third closes it:
- **two readers**: the macro reads effects from your tokens, and `cargo psync check` reads them
  again from the compiler's MIR; a disagreement is reported ([Checking rewrites](./safety/check.md));
- **watching runs** (planned): tests record every file, URL and key actually touched, and fail if
  one is missing from the effect list;
- **proving it** (prototype): [Charon](https://github.com/AeneasVerif/charon) turns a Rust
  function into Lean, Lean computes its footprint itself, and proves the certificate covers it.
  `verify/CharonDrain.lean` does this end to end for a small crate (`schedule_sound`).

## Why it matters to you

- You can read a plan and a proof instead of trusting a clever macro.
- A bug in the scheduler cannot hide: it would have to get past Lean. This week Lean rejected one
  certificate encoding (a service reached through a free function was described too coarsely),
  and the encoding was fixed.
- When you contribute, you know which proof covers your change: a new effect kind needs a place
  encoding (layer 2), and a new way of scheduling needs the checker to accept it (layer 3).

### Quiz

1. psync runs `posts` and `avatar` side by side. Which layer says that is safe *for this
   function*, and which says it is safe *in general*?
2. What would go wrong, and in which layer, if `db.posts` secretly wrote to the cache?
3. Why is `profilePageWrong_rejected` worth proving, when `check_sound` is already proved?

<details>
<summary>Answers</summary>

1. Layer 4 (its certificate) for this function; layers 1–3 in general.
2. The effect list would miss a write, so `hind` would be false: the certificate would be checked,
   but about the wrong function. That is the assumed part, and why effects are cross-checked,
   watched, and (planned) proved.
3. `check_sound` only says that *yes* means safe. A checker that always says *no* would satisfy it
   too, and be useless. `profilePage_ok` (the right plan is accepted) together with
   `profilePageWrong_rejected` (the wrong one is refused) shows that `check` tells them apart.

</details>
