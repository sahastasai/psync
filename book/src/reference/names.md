# Names psync knows

psync reads tokens, not types, so much of what it decides comes from names: a method called
`delete_pod` writes, a call to `sleep` is a barrier, `len` does not change its receiver. This page
shows every such list, included straight from the source when the book is built, so it is always
the list psync uses. Each list is a Rust constant; the comment above it says what it is for.

You can extend the verb lists for your own API with
`#[psync::graph(effects(read(..), write(..), ordered(..)))]` ([Attributes](attributes.md)), mark a
whole function with `calls = ..`, or mark one statement with a hint. To change a list for
everyone, see [Adding an effect rule](../contributing/effect-rule.md): every list change needs a
test.

## Definitions

- A **name list** is a Rust constant in psync's source whose entries psync compares names
  against: verbs, pure methods, barriers, blocking calls.
- A **verb** is the first `_`-separated word of a method or function name (`delete` in
  `delete_pod`).
- A name **decides** a call when psync takes it as a fact about the call's effect, in place of
  a spec or a compiler fact.

## How a name is matched

For the **verbs** (the first three lists), psync takes the called method's name, and its *first
word*: the name with a leading `try_` or `async_` removed, cut at the first `_`. The name matches
a list when either the whole name or its first word is in it. `delete_namespaced_pod` has the first
word `delete`, a write verb; `try_send` has `send`, an ordered verb; `list_objects_v2` has
`list`, a read verb. The lists are tried in this order, and the first match wins:

1. your `ordered(..)`, then your `write(..)`, then your `read(..)`;
2. the Redis commands (ordered, then writes, then reads);
3. the ordered verbs, then the write verbs, then the read verbs.

An HTTP method (`Method::GET`) and an SQL statement or Redis command given as a literal decide
before any of these.

A name in none of them is **unclassified**: the call is taken as an ordered write to anything,
and the explanation lists it. `calls = read` takes every unclassified call of the function as a
read; `guess` does too, as psync did before 2026-11-28, with a warning at every build. In a method chain, the first verb decides
(`client.get(url).header(..).send()` reads).

The other lists match a method or macro name exactly, except the read prefixes, which match the
start of a method name.

## Service verbs (`effects/names.rs`)

Used for any awaited call that is not a file, network, environment, process or SQL operation.

```rust,ignore
{{#include ../../../psync-graph/src/effects/names.rs:read-verbs}}
```

```rust,ignore
{{#include ../../../psync-graph/src/effects/names.rs:write-verbs}}
```

```rust,ignore
{{#include ../../../psync-graph/src/effects/names.rs:ordered-verbs}}
```

## Redis (`effects/names.rs`)

The `redis` crate's methods are named after the commands, and most command names are not verbs.
These lists are tried before the verbs, by the whole name or its first word, so `get_del` (which
deletes) is a write. A `redis::cmd("..")` with a literal command is looked up here and then in the
verbs; one psync cannot read is a write. See [Side effects](../safety/effects.md).

```rust,ignore
{{#include ../../../psync-graph/src/effects/names.rs:redis}}
```

## Files and the network (`effects/names.rs`)

A call through `fs`, `File`, `OpenOptions` or `DirBuilder` reads if its last path segment is in
`FS_READS` (and it is not built with `OpenOptions`), and writes otherwise. A method of a
`Path` with no arguments reads the file system when it is in `PATH_FS_READS`. A call through
`TcpStream`, `UdpSocket`, `TcpListener`, `UnixStream` or `net` writes if its last segment is in
`NET_WRITES`, and reads otherwise.

```rust,ignore
{{#include ../../../psync-graph/src/effects/names.rs:fs-reads}}
```

```rust,ignore
{{#include ../../../psync-graph/src/effects/names.rs:path-fs-reads}}
```

```rust,ignore
{{#include ../../../psync-graph/src/effects/names.rs:net-writes}}
```

## SQL statements (`effects/names.rs`)

For a call that runs SQL from a string literal, the statement's first word decides (a `WITH` is
read through to the statement it introduces). Any word of `SQL_WRITE_WORDS` in a reading statement
makes it a write. A first word in neither list, or a statement psync cannot read, is a write.

```rust,ignore
{{#include ../../../psync-graph/src/effects/names.rs:sql-reads}}
```

```rust,ignore
{{#include ../../../psync-graph/src/effects/names.rs:sql-writes}}
```

```rust,ignore
{{#include ../../../psync-graph/src/effects/names.rs:sql-write-words}}
```

## Reads and writes of variables (`access.rs`)

A method call on a variable that is `mut` (or a handle such as `&mut`) writes the variable,
unless the method is in `PURE_METHODS` or starts with one of `READ_PREFIXES`. A method in
`ORDERED_METHODS` writes its receiver whatever the receiver is, even through `&self`: a channel
or a socket changes when you use it. See [Reads and writes from tokens](../internals/access.md).

```rust,ignore
{{#include ../../../psync-graph/src/access.rs:pure-methods}}
```

```rust,ignore
{{#include ../../../psync-graph/src/access.rs:read-prefixes}}
```

```rust,ignore
{{#include ../../../psync-graph/src/access.rs:ordered-methods}}
```

## Barriers and blocking calls (`classify.rs`)

A statement that awaits one of `GUARD_AWAITS` and keeps the guard, awaits one of `DELAY_AWAITS`,
or calls one of `CLOCK_CALLS` (outside closures and async blocks) is a **barrier**: it keeps its
place. In a synchronous function, so is a `let` whose value calls one of `GUARD_METHODS` with no
arguments (`let g = m.lock().unwrap();`): the guard is held afterwards. The early-exit
macros `bail!`, `ensure!`, `try!`, `return_err!` and `fail!` are exits. See
[Classifying statements](../internals/classification.md).

A statement using one of `AWAITING_MACROS` is a barrier too, and its effects are unknown writes:
the macro awaits calls psync cannot see ([Cancellation, timeouts and
`select!`](../guide/exits.md#cancellation-timeouts-and-select)).

```rust,ignore
{{#include ../../../psync-graph/src/classify.rs:awaiting-macros}}
```

```rust,ignore
{{#include ../../../psync-graph/src/classify.rs:guard-awaits}}
```

```rust,ignore
{{#include ../../../psync-graph/src/classify.rs:delay-awaits}}
```

```rust,ignore
{{#include ../../../psync-graph/src/classify.rs:clock-calls}}
```

```rust,ignore
{{#include ../../../psync-graph/src/classify.rs:guard-methods}}
```

In synchronous code ([Phase II](../phase2/using.md)) a statement **blocks**, and so plays the part of
an await, when it names one of `NET_PATHS` (or `reqwest::blocking`) and calls one of
`NET_WAITS`, or builds a `Command` and calls one of `PROCESS_WAITS`.

```rust,ignore
{{#include ../../../psync-graph/src/classify.rs:net-paths}}
{{#include ../../../psync-graph/src/classify.rs:net-waits}}
{{#include ../../../psync-graph/src/classify.rs:process-waits}}
```

## Pure code (`classify.rs`, `loops/items.rs`)

Logging macros are treated as pure, so a `debug!` between two awaits does not split them. The pure
macros build values. `TOTAL_METHODS` are the methods an expression may call and still be
evaluated ahead of a loop for every item (to compute a file path for a run-time check).

```rust,ignore
{{#include ../../../psync-graph/src/classify.rs:log-macros}}
{{#include ../../../psync-graph/src/classify.rs:pure-macros}}
```

```rust,ignore
{{#include ../../../psync-graph/src/loops/items.rs:total-methods}}
```

## Hints (`classify.rs`)

The attribute names psync reads on statements, as `#[psync::NAME]` (only `graph` may also be written bare, when imported)
([Hints](attributes.md#hints)):

```rust,ignore
{{#include ../../../psync-graph/src/classify.rs:hints}}
```

## Exercises

1. Is `client.try_publish_batch(msgs).await` a read, a write or an ordered write? And
   `store.fetch_or_create(key).await`?
2. `let n = queue.len();` and `queue.drain(..);` both use a `mut queue`. Which writes `queue`?
3. In a synchronous function, which of these is a barrier: `let t = Instant::now();`,
   `let g = m.lock().unwrap();`, `let s = name.to_string();`?

<details><summary>Answers</summary>

1. `try_publish_batch` loses `try_`, and its first word is `publish`: an ordered write.
   `fetch_or_create` has the first word `fetch`, a read verb, so psync takes it as a read. The name
   misleads: it may create. Your own lists are tried first and match whole names, so
   `#[psync::graph(effects(write(fetch_or_create)))]` makes it a write.
2. `len` is in `PURE_METHODS`, so it reads. `drain` is in no list and does not start with a read
   prefix, so on a `mut` variable it writes.
3. The first (a clock call) and the second (a lock guard bound with `let`). `to_string` is pure.

</details>

## What you can now decide yourself

- Why psync took a call as a read, a write or a barrier: find its name, or its verb, in a list
  here.
- Whether to add a name to a list (for everyone, with a test) or declare it for your own API
  (`effects(..)`, a spec).

## Where to start reading

- Ellen Arteca, Frank Tip and Max Schäfer, *Enabling additional parallelism in asynchronous JavaScript applications*, ECOOP 2021: a table of known calls.
- Roy Fielding, Mark Nottingham and Julian Reschke (eds.), *HTTP Semantics*, RFC 9110, 2022: HTTP's own classification of methods.

For a name psync does not know, read the library's documentation of what the call promises. [The literature, mapped](../literature.md#effect-systems) places this line among the others.
