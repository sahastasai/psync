# What psync promises, and what it proves

Before any machinery, here is the promise, in one sentence:

> **Your function, rewritten by psync, returns what the function you wrote returns, and leaves the
> world (files, services, keys) as it would have, provided the declared effects and the
> model assumptions hold.** Independent waits can overlap.

This page shows what stands behind that sentence. Read it now for the shape. The
[full walk through every theorem](./safety/certificates.md) comes at the end of the book, once you
have seen the code each one is about.

## A function to keep in mind

```rust,ignore
#[psync::graph(effects(read(user, posts, avatar)))]
async fn profile_page(db: &Db, cache: &Cache, id: u64) -> Result<Page, Error> {
    let user = db.user(id).await?;               // 60 ms
    let posts = db.posts(user.id).await?;        // 125 ms
    let avatar = cache.avatar(user.id).await?;   // 22 ms, or a fetch on a miss
    Ok(Page { user, posts, avatar })
}
```

The annotation declares these calls to be reads. If that declaration is true (in particular,
a cache miss must not introduce an observable write), `posts` and `avatar` can run side by side
after `user`. Unknown calls without an effect declaration are conservatively ordered.
The question this page answers: **how do we know that was allowed?**

## Five layers

![The five layers of psync's proofs: the world, places and real APIs, the checker, certificates, and the promise.](./images/proofs.svg)

Read the picture from the bottom up. Each layer is a set of [Lean](./foundations/proofs.md)
theorems (machine-checked proofs) that stands on the one below.

1. **The world** (`verify/World.lean`, `Schedule.lean`). Operations independent under the
   model can be reordered without changing its outcome. API rules determine independence;
   different places alone are not enough. A group of independent operations, a *level*,
   can run in any modeled interleaving. The theorem is `levels_correct`: *any run of a schedule
   of levels equals running everything in order.*
2. **Places and modeled APIs** (`Footprint.lean`, `Specs.lean`). A *place* is a name for what an
   operation touches: `w/fs/t/out/a` is the file `out/a`. These theorems show that "do these two
   places overlap?" is computed right (`out` contains `out/a`; `out/a` and `out/b` are apart), and
   that the modeled interfaces obey their specifications: `httpSpec_sound` proves that a GET
   and a PUT on disjoint paths commute in its HTTP model, for every modeled POST handler.
   Applying it to a live server requires that server to satisfy the model.
3. **The checker** (`Cert.lean`). `check` is a small program that reads a plan and says yes or no.
   `check_sound` proves: **if `check` says yes and its independence hypothesis holds,
   every modeled run of the plan ends as the modeled program run in order does.** And it is not a rubber stamp: `profilePageWrong_rejected` shows it saying
   no to a plan that runs a write beside a read of the same thing.
4. **Certificates** (`Certs.lean`). For supported functions in psync's examples and tests, the
   macro writes down its plan and the places each statement touches, and Lean runs `check` on it.
   The [certificate reference](./safety/certificates.md) describes the checked examples and how to
   regenerate them. A certificate rejected by `check` fails its acceptance theorem.
5. **The promise** follows for a certified function when these modeled results apply to its
   execution and the bridge assumptions hold.

## The bridge to the real program

`check_sound` has a hypothesis, `hind`: *every pair declared independent by the certificate
is independent in the chosen semantics.* Accurate effects are part of establishing this bridge.
If psync's effect analysis missed a conflicting write, the proof could describe a different
function from the one that runs.

This bridge is a proof obligation, not a guarantee about arbitrary Rust programs or services.
The [full reference](./safety/certificates.md) explains the remaining assumptions and three
approaches to narrowing the gap:

- **two readers**: the macro reads effects from your tokens, and `cargo psync check` reads them
  again from the compiler's MIR; a disagreement is reported ([Checking rewrites](./safety/check.md));
- **watching runs** (planned): tests record every file, URL and key actually touched, and fail if
  one is missing from the effect list;
- **proving it** (prototype): [Charon](https://github.com/AeneasVerif/charon) turns a Rust
  function into LLBC, and a script translates supported LLBC into a Lean fragment. Lean checks
  its summaries and schedule; the faithfulness of that translation is trusted.
  `verify/CharonDrain.lean` proves `schedule_sound` for its translated fragment under its stated
  hypotheses; this does not establish the bridge for every Rust function.

## Why it matters to you

- You can read a plan and a proof instead of trusting a clever macro.
- Lean rejects a certificate whose plan fails the modeled checker. Connecting that result to
  executed Rust still requires the effect and code-generation assumptions described in the reference.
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
2. The effect list could miss a conflict, so `hind` may fail: the certificate would be checked,
   but about the wrong function. That is why effects are cross-checked, with observation and
   translation proofs offering further checks in their supported scopes.
3. `check_sound` only says that *yes* means safe. A checker that always says *no* would satisfy it
   too, and be useless. `profilePage_ok` (the right plan is accepted) together with
   `profilePageWrong_rejected` (the wrong one is refused) shows that `check` tells them apart.

</details>
