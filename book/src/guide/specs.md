# Resource specs

A **spec** says what one method of a resource does to it: whether a call reads, writes, or writes
in an order that matters. psync guesses this from the method's name (`get` reads, `post` writes),
and a spec replaces the guess with a declaration. Write one when the name misleads, as with a
search sent as an HTTP `POST`, which only reads.

A spec is a fact about an **API**, not about one call. So you write it once, and it holds wherever
that method is used. That is the difference from [hints](./hints.md) like `independent` and
`speculate`, which are facts about two particular statements.

## Run it first

The guide's running example is `profile_page` from [Project: concurrency by hand](../by-hand.md),
grown one chapter at a time in
[`examples/profile.rs`](https://github.com/sahastasai/psync/blob/main/examples/profile.rs). It runs
each function as written (`#[psync::graph(off)]`) and with psync, and checks that both return the
same value. Every API call takes 100 ms. Here, the page adds related posts from a search, which the
API takes as an HTTP `POST`:

```sh
cargo run --example profile --no-default-features -- specs
```

```text
specs: related(7), a search sent as a POST
  as written                  200 ms  2 calls
  psync, name guessed         200 ms  2 calls
  psync, #[psync::spec(read)] 100 ms  2 calls
```

```rust,ignore
#[psync::graph(effects(read(user, posts, avatar, friends)))]
async fn related(api: &Api, user_id: u64) -> Result<Vec<String>, Error> {
    let posts = api.posts(user_id).await?;
    #[psync::spec(read)]
    let related = api.post_search("rust").await?;
    Ok(posts.into_iter().chain(related).collect())
}
```

From its name, psync guesses that `post_search` writes, so it waits for `posts`. The spec says it
only reads, and the two overlap.

The two graphs psync built, drawn from its reports. The guessed write orders the search after `posts`; the spec removes the edge:

{{#include ../figures/graph-related_guessed.svg}}

{{#include ../figures/graph-related.svg}}

## Definitions

- A **resource** is something outside the function that calls act on: a file, a service, a
  database, a queue.
- A **method** is one operation of a resource's API, such as `Search::query`.
- A call **reads** when it changes nothing, **writes** when it may change the resource, and is
  **ordered** when, besides changing it, the order of such calls is observable even on different
  targets: `send`, `append`.
- A call's **target** is the part of the resource it touches: a key, a path, an index.

## The form

```text
Type::method = access
```

| Access | Means |
|---|---|
| `read` | calls only read: two of them never conflict, and they conflict with this resource's writes |
| `write` | calls change the resource |
| `ordered` | calls change it, and their order is observable even on different targets (`send`, `append`) |
| `…(target = N)` | argument `N` (0 is the first after the receiver) names what the call touches: two calls with different literal targets do not conflict |
| `…(commutes)` | two calls of this method commute with each other, like counter increments or set inserts |

`Type` is the receiver's type as written, compared by its last path segment (`es::Search` and
`Search` are the same). `*` means any receiver.

## Where specs come from

The same form is written in four places. psync uses the first one that has a spec for the call:

| Where | Written as | For |
|---|---|---|
| at first use, in code | `#[psync::spec(read)]` on the statement | a method you use one way, in this function |
| per project | `[spec]` in the crate's `psync.toml` | your project's view of an API |
| exported by a crate | `#[psync::spec(read)]` on the method's definition | an upstream crate describing its own client (planned) |
| shipped with psync | psync's tables | open standards: HTTP methods, Redis commands, S3 operations, the file system |

If no spec applies, psync guesses from the name, as described in [Side effects](../safety/effects.md).

The older per-function form, `#[psync::graph(effects(read(user, posts)))]`, still works. It lists
methods whose calls, in this one function, read (`read(..)`), write (`write(..)`) or write in an
order that matters (`ordered(..)`). It comes after the two declared forms above and before
psync's shipped specs. The report marks each call it classified with
``spec: `effects(..)` in the attribute``, so you can tell it apart from a guess from the name:

```text
n0: user = user()? [await] {read `api` `user_id` (user; spec: `effects(..)` in the attribute)}
```

Two declared specs (at first use, or in `psync.toml`) that disagree about the same method are a
compile error. The error names both sources:

```text
error: conflicting specs for `Stats::bump`: `write(commutes)` (psync.toml:2) and `read` (first use, line 29)
```

A project spec may replace one of psync's shipped specs. The report then shows the project's.

## At first use, remembered

```rust,ignore
#[psync::graph]
async fn search(es: &Search, a: &str, b: &str, c: &str) -> Result<u32, E> {
    let early = es.post_search(c).await?;
    #[psync::spec(read)]
    let x = es.post_search(a).await?;
    let y = es.post_search(b).await?;
    Ok(early + x + y)
}
```

```text
region 0:
  n0: early = post_search()? [await] {write `es` `c` (post_search)}
  n1: x = post_search()? [await] {read `es` (post_search; spec: first use, line 4)}
  n2: y = post_search()? [await] {read `es` (post_search; spec: remembered from first use, line 4)}
  n0 -> n1 (write `es` `c` (post_search) vs read `es` (post_search; spec: first use, line 4))
  n0 -> n2 (write `es` `c` (post_search) vs read `es` (post_search; spec: remembered from first use, line 4))
  level 0: n0
  level 1: n1 || n2
  relies on P11a for `es`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
```

Read the report line by line:

- `n0` comes **before** the hint, so the spec does not cover it. psync guesses a write from
  `post`, and both later searches wait for it.
- `n1` carries the hint: `spec: first use, line 4`.
- `n2` is a later call of the same method, so psync **remembers** the spec and says where it came from.

What "remembered" covers today:

- later calls of the **same method**, in the **same function**;
- on receivers of the **same written type** (`es: &Search` here, so any `Search`). If the
  receiver's type is not written (`self.client`, or a `let` without a type), only the **same
  receiver expression** is covered.

Remembering across functions needs the compiler's view of the whole crate. That is under discussion.
Until then, a spec you need in several functions belongs in `psync.toml`.

When a statement calls several methods (`http.post(u).json(&q).send()`), name the one the spec
is for: `#[psync::spec(post = read)]`.

## Per project: `psync.toml`

Next to the crate's `Cargo.toml`:

```toml
[spec]
"es::Search::post_search" = "read"
"Stats::bump"            = "write(commutes)"
"Api::get_or_create"     = "write"
```

psync reads the file when it expands each function, and cargo rebuilds when it changes.

## When the receiver's type is not written

The macro sees tokens only. In `self.api.get_or_create(k)`, it does not know that `self.api` is
an `Api`. A spec for a typed receiver might then be for another type with a method of the same
name. psync therefore uses it **only where it is more cautious than the name's guess**:

```text
n0: a = get_or_create()? [await] {write `self.api` (get_or_create; spec: psync.toml:2, kept: receiver type unknown, spec is more cautious)}
```

`get_or_create` starts with `get`, so the name says "read". The spec says "write", and the write
is kept. A `read` spec for a method whose name says `write` is not used on an unknown receiver.
To make it apply, write the receiver's type (`let api: &Api = &self.api;`), or put the hint on the
call itself.

This rule can only add order, never remove it, so an unknown type never makes the schedule wrong.

## What a spec assumes

Like `independent`, a spec is a promise that no tool checks today. The proof takes the effects
it is given as true ([What a hint assumes](../contributing/hints.md#what-the-proof-assumes)). A
spec is easier to review than a hint, though. It sits in one place, says one thing about one
method, and the report names it at every call it decides.

## Exercises

1. In the `search` example, move `#[psync::spec(read)]` to the first statement. Predict the
   report.
2. A project's `psync.toml` says `"Search::post_search" = "write"`, and a function has
   `#[psync::spec(read)]` on a `post_search`. What happens?
3. `self.store.put_blob(k, v)` writes a content-addressed blob: writing the same key twice
   stores the same bytes. Which spec would you write, and why is `commutes` not enough on its own
   to let two `put_blob`s overlap after a `?`?

<details>
<summary>Answers</summary>

1. All three calls are now at or after the first use, so all three are reads: one level,
   `n0 || n1 || n2`. `n0` shows `spec: first use, line 3`, and the other two show
   `remembered from first use, line 3`.
2. A compile error naming both sources, `psync.toml:N` and `first use, line M`. Two declared
   specs must not disagree. Fix whichever one is wrong.
3. `"Store::put_blob" = "write(target = 0, commutes)"`. The target lets puts to different literal
   keys overlap, and `commutes` lets two puts of the same key overlap. That is not enough, because a
   `?` between them still gives the exit edge: psync never performs a write that sequential code
   might not have reached. That is what `#[psync::speculate]` is for, and it is a separate fact.

</details>

## What you can now decide yourself

- Whether a method needs a spec: when its name says something its behaviour does not.
- Where to put one: next to the call (first use), or in the crate's `psync.toml`.
- Whether a spec is true for your service, which is the one thing about it psync cannot check.

## Where to start reading

- William Weihl, *Commutativity-based concurrency control for abstract data types*, IEEE Transactions on Computers, 1988: commutativity as the basis for concurrency.
- Austin Clements, M. Frans Kaashoek, Nickolai Zeldovich, Robert Morris and Eddie Kohler, *The scalable commutativity rule*, SOSP 2013: commutativity as seen through an interface.
- Roy Fielding, Mark Nottingham and Julian Reschke (eds.), *HTTP Semantics*, RFC 9110, 2022: what HTTP methods promise: safe, idempotent.

Backward from the scalable commutativity rule to Weihl; forward, papers citing it that mention *specification* or *API*. [The literature, mapped](../literature.md#commutativity) places this line among the others.
