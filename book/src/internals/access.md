# Reads and writes from tokens

The heart of the dependency analysis is `access::scan`. It approximates what a statement reads
and writes from its tokens alone. There are no types and no name resolution.

## Definitions

- An **access path** is a variable followed by fields and indexes: `self.groups`, `conn.inner`,
  `buf`. It names a place in the program's memory.
- Two paths **overlap** when one is a prefix of the other: `self.groups` overlaps `self` and
  `self.groups.len`, not `self.group`.
- An **ordered method** is one whose calls on one receiver must keep their order even through a
  shared reference: `send`, `next`, `write_all`.
- An **edge** `a -> b` says `b` must wait for `a`. Its **reason** is the first rule that requires
  it, and the report prints it.

## Access paths

```rust,ignore
pub(crate) struct Access {
    pub uses: Set,    // every variable-like identifier mentioned (drives def-use edges)
    pub writes: Set,  // root identifiers of written paths
    pub rpaths: Set,  // access paths read, such as `self.client`
    pub wpaths: Set,  // access paths written, such as `self.groups`
}
```

For each identifier that could be a variable, `scan` follows `.field` and `[index]` to the place
being accessed. That gives `self.groups`, `conn.inner` or `buf`. Identifiers right after a `.`,
before `::`, lifetimes and keywords are skipped. Identifiers inside `format!`-style string literals
(`"{name}"`) count as reads.

Paths are compared by prefix. `self.groups` overlaps `self` and `self.groups.len`, but not
`self.group`. So a loop can write `self.groups` while its prefetched requests read `self.client`.

## What counts as a write

A path is written when:

| Form | Example |
|---|---|
| `&mut path` | `read_row(&mut conn, 1)` |
| assignment or compound assignment | `total += x`, `self.state = s` |
| a method call on a `mut` binding or `&mut` handle, unless the method looks read-only | `v.push(x)` on `let mut v` |
| an **ordered** method on any receiver | `tx.send(v)`, `stream.next()`, `file.write_all(b)` |
| a `&mut` handle passed along whole | `helper(conn)` where `conn: &mut Connection` |

The ordered methods keep their relative order on one receiver even through `&self`:

```text
send send_all try_send recv try_recv next try_next feed write write_all flush
read_exact read_to_end read_to_string shutdown close execute commit rollback
```

A method counts as read-only if it is in the pure list (`clone`, `len`, `iter`, `is_some`, ...) or
starts with one of these prefixes:

```text
is_ has_ get as_ to_ contains len iter keys values first last count unwrap expect
starts_with ends_with clone map ok err list fetch find load query lookup describe
stat head exists search resolve download retrieve
```

The prefix list only matters for receivers that psync already knows are mutable. A call like
`v.get(k)` on `let mut v` stays a read. `v.insert(k, x)` is a write.

## Which statement owns which names

Bindings made inside a statement, such as match arms or nested `let`s, belong to that statement.
They are removed from its writes, so a match arm binding `x` does not conflict with an outer `x`.
Uses of `#[psync::fresh]` bindings are removed entirely, because each branch makes its own copy.

## Edges

`schedule::depends(a, b)`, for an earlier `a` and a later `b`, adds an edge for the first of:

1. **data flow**: `b` uses a name that `a` defines;
2. **rebinding**: both define the same name;
3. **shadowing**: `b` defines a name that `a` uses;
4. **conflict**: `a` writes a path that overlaps something `b` reads or writes, or `b` writes a path
   that `a` reads;
5. **side-effect conflict**: their effects on files, services or other outside resources conflict
   (`effects::conflicts`, see [Side effects](../safety/effects.md)), unless either is marked
   `#[psync::independent]`. Under `consistency = strict`, a declared independence does not
   exempt two calls on a service, since another client may still see their order
   ([The shared world](../safety/shared-world.md)). The reason names both effects;
6. **exit before a write**: `a` may exit or panic, and `b` writes something outside the program
   or is an ordinary statement that may change something (it writes a path, or calls a function,
   method or macro not known to be pure), unless `b` is marked `#[psync::speculate]`. The reason
   is ``may exit before `op` runs``. An ordinary statement counts because psync cannot see what it
   changes: `audit.push(id)` on a `&mut` parameter outlives the exit as a file does. A guard such
   as `if stop { return Ok(0); }` changes nothing, so it may still run ahead;
7. **effect order**: both are ordinary statements.

Two reads of the same path never conflict.

## What the token analysis cannot see

These limits come from working on tokens. Each one is either guarded by the compiler, or covered
by a rule above:

- **Aliasing through shared references.** `a.f()` and `b.g()` on two `&` handles to the same
  `RefCell` look independent. A `RefCell` borrowed mutably twice at once panics at run time. A
  `Mutex` serializes, and an async lock is a barrier anyway.
- **Hidden `&mut`.** A method taking `&mut self` on a binding not declared `mut` looks like a read.
  If two such calls overlap, the borrow checker rejects the generated code.
- **Effects behind calls.** `store.put(k, v).await` on a shared handle is neither ordered nor
  `&mut`. The [side-effects chapter](../safety/effects.md) covers how psync recognizes such calls.
- **Method names are conventions.** A method called `get_and_increment` starts with `get`.
  Read-only prefixes only apply to receivers already known to be mutable, so this mostly matters
  for `mut` bindings.

## Exercises

Predict the edges, then check with `psync-expand FILE LINE`:

```rust,ignore
#[psync::graph(effects(read(three)))]
async fn f(&mut self, api: &Api) -> usize {
    let mut seen = Vec::new();
    let a = self.client.fetch(1).await;
    self.groups.push(a);
    let n = seen.len();
    let b = self.client.fetch(2).await;
    seen.push(b);
    let c = api.three(format!("{n}")).await;
    n + c
}
```

1. `self` is `&mut`. Why can the second `fetch` run while `self.groups.push(a)` writes `self`?
2. Which edge keeps `seen.push(b)` after `let n = seen.len();`, and what is its reason?
3. `three` takes `format!("{n}")`. Is there an edge from `n`?
4. Why does `seen.push(b)` wait for `self.groups.push(a)`, although they touch different places?

<details>
<summary>Answers</summary>

1. Paths are compared by prefix: `self.groups` does not overlap `self.client`. And `fetch` is a
   read-only prefix, so a call through `self.client` reads it, although `self` is `&mut`.
2. ``n3 -> n5 (writes `seen`)``: `len` reads `seen` and `push` writes it, an anti-dependence.
   Reordering them would change `n`.
3. Yes, ``n3 -> n6 (reads `n`)``. Names inside `format!` strings count as reads.
4. ``n2 -> n5 (effect order)``: both are ordinary statements, and ordinary statements never change
   order relative to each other, whatever they touch. The report lists five levels:
   `n0`, then `n1->n2 || n4`, then `n3`, `n5` and `n6`, one per level.

</details>

## What you can now decide yourself

- Whether two statements touch the same place, from their access paths, and which edge rule
  orders them.
- Whether a method on a `mut` binding counts as a write: it does unless it is pure or starts
  with a read-only prefix.
- Which limits of tokens matter for your code, and which the borrow checker covers for you.

## Where to start reading

- A. J. Bernstein, *Analysis of programs for parallel processing*, IEEE Transactions on Electronic Computers, 1966: read and write sets.
- Lars Ole Andersen, *Program analysis and specialization for the C programming language*, PhD thesis, DIKU, 1994: points-to analysis by inclusion.
- Bjarne Steensgaard, *Points-to analysis in almost linear time*, POPL 1996: points-to analysis by unification.

Forward from Andersen and Steensgaard, the alias-analysis literature; psync's token analysis is the cheapest end of it. [The literature, mapped](../literature.md#dependence-and-traces) places this line among the others.
