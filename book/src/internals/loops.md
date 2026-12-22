# Loop rewriting

`loops/` handles `for` loops (always considered) and `while` loops (only with
`#[psync::independent]`). For a `for` loop, `rewrite_loop` does three steps:

1. **Flatten** a directly nested `for` into one loop over pairs, when that is the same loop.
2. Try **prefetch**.
3. If prefetch is refused, try **fission**, then prefetch the second half.

Either way it records a `LoopReport`. Loops are rewritten only in async code: a loop of
synchronous code is left as written (Phase II does not prefetch loops yet).

## Definitions

- A loop's **prefix** is the awaited work at the front of its body that depends only on the
  current item.
- **Prefetching** starts the prefixes of later items while earlier items are still being
  processed, up to `bound` at a time.
- State is **carried** when one iteration writes what a later one reads: a counter, a `Vec`
  being filled.
- **Fission** splits one loop into two: a first loop over the cheap work before the first await,
  and a second, prefetched loop over the rest.
- **Flattening** turns a loop directly inside a loop into one loop over pairs.

## The loop scope

```rust,ignore
struct LoopScope {
    local: Set,                   // the loop pattern and everything bound inside the body
    carried: Set,                 // places the body writes that outlive an iteration
    independent: bool,            // #[psync::independent]
    terminates: bool,             // the body may end the loop (`?`, `return`, `break`)
    speculate: bool,              // #[psync::speculate] on the loop or the function
    carried_effects: Vec<Effect>, // side effects whose target is the same in every iteration
}
```

`LoopScope::refuses` refuses a candidate prefix node, in this order, when:

1. the loop `terminates`, the node writes something outside the program, and neither the loop nor
   the node is marked `speculate`. Later items' writes would happen before an earlier item ends
   the loop;
2. it writes a file or service whose target does not mention a per-iteration name, so every
   iteration writes the same thing;
3. its side effects conflict with `carried_effects`;
4. it writes a non-local path;
5. it reads a path in `carried`.

`independent` skips checks 2 to 5, but not 1: knowing that iterations do not depend on each other
says nothing about work done after the loop should have ended.

## Taking the prefix

`take_prefix` walks the body from the front:

- Bindings and awaits are taken while they pass the scope check. They are classified in relaxed
  mode, so non-pure per-iteration bindings may join.
- Further on, an awaited statement may still join if nothing left behind before it could exit the
  iteration, or touches what it touches.
- Awaits in scrutinees, call arguments and `if` branches are hoisted first (the same splits as
  [Exposing hidden awaits](./hoisting.md)).
- `if c { <awaited work>; rest }` becomes a guard binding, `hoist_guard`.
- `if c { ..; continue }` with a pure `c`, followed by awaited work, becomes an inverted guard,
  `invert_guard`: `let g = if c { None } else { Some(<work>) };`. The rest of the body then
  unpacks `g` with `let Some(..) = g else { unreachable!(..) }` after the original guard. When the
  guard did not exit, its condition was false, so `g` is `Some`.

## Prefetch

The prefix becomes one chain (see [Generated code](./codegen.md)). The pattern's bindings and the
prefix's bindings are handed to the rest of the body:

```rust,ignore
let __psync_iter = <iter>;
let __psync_each = ::psync::__private::over_at::<2, true, false, false, _, _, _>(&__psync_iter, async |<pat>| { <prefix chain> });
let __psync_futures: ::psync::__private::Vec<_> = IntoIterator::into_iter(__psync_iter)
    .map(|__psync_item| __psync_each(__psync_item))
    .collect();
let __psync_items = ::psync::__private::join_all_bounded(__psync_futures.into_iter(), <bound>).await;
<label> for (<exit slots>, __psync_out) in __psync_items {
    <re-raise this item's exits>
    let <bindings> = __psync_out.unwrap();
    <rest of the body>
}
```

Two parts of this shape exist because of real compile failures:

- **`over`** is an identity function with a bound, `F: AsyncFn(I::Item) -> T`. A closure defined on
  its own cannot have its parameter type inferred from later use. Passing it through `over` gives the
  parameter the iterator's item type.
- **The futures are collected before the await**, in the function itself, not inside a generic
  helper. rustc can then prove the state held across the await is `Send`, even when items carry
  lifetimes (`Box<dyn Trait + Send>`). It cannot prove that for an iterator adapter or a helper's
  future. This came up in DataFusion's writer shutdown.

Futures are lazy, so collecting them starts nothing. `join_all_bounded` starts at most `bound` at a
time.

## Checking per-item files

Prefetching runs item 3's prefix before item 2's rest. That is safe when each item touches its own
files, which a list with duplicates breaks:

```rust,ignore
for name in names {
    let path = dir.join(name);
    let old: u32 = fs::read_to_string(&path).await?.parse()?;
    std::fs::write(&path, (old + 1).to_string())?;
}
```

Run ahead over `["a", "b", "a"]`, both reads of `a` see `0`, and `a` ends at `1` instead of `2`.
So when a file the loop touches is computed from the item, and the prefix touches one of them,
and one is written, the macro evaluates those paths for every item before it starts any:

```rust,ignore
let __psync_iter: Vec<_> = IntoIterator::into_iter(<iter>).collect();
let __psync_distinct: bool = {
    let mut __psync_seen = Vec::<(ItemTarget, bool)>::new();  // target, written
    __psync_iter.iter().all(|__psync_r| {
        let <pat> = __psync_r;                                // the item's names, by reference
        let __psync_mine = [(ItemTarget::path(&(dir.join(name))), true), /* ... */];
        // no target of this item overlaps one of an earlier item, where either writes it
        let ok = __psync_mine.iter().all(|(k, w)| __psync_seen.iter().all(|(s, sw)| !((*w || *sw) && k.overlaps(s))));
        __psync_seen.extend(__psync_mine);
        ok
    })
};
if __psync_distinct { <the prefetched loop> } else { <the loop as written> }
```

The paths that count are the prefix's (reads and writes) and the rest's writes. Two reads of one
file do not need ordering. A path is compared after `Path::components`, which drops `.` and
repeated separators, so `dir/./a` and `dir/a` are one file. Two paths overlap when one is the
other or a directory containing it: an item that writes `out/a` and one that removes `out` are
ordered. (The first version compared paths for equality, and missed that.) Symlinks, hard links, case-folding
file systems and a relative path against an absolute one can still make two different strings
name one file under `path_text`. By default items are compared by
[file identity](./schedule.md#owned-files-files-not-spellings) (`ItemTarget::file`), which sees
through symlinks and hard links.

A path is evaluated ahead only when that is harmless:
- it is **total**: names, fields, references, `format!`, `join`, `with_extension`, `to_path_buf`
  and the like, and `Path::new`/`PathBuf::from`. There is no indexing, no arithmetic, and no other
  call, because evaluating it for an item the loop never reaches must not panic;
- it depends only on the **loop pattern**, or on a `let` in the body bound once to a total value
  (`let path = dir.join(name)`), which is substituted;
- the pattern can bind **by reference**, which `mut` inside a tuple pattern prevents.

When one of these fails, as for `let path = api.locate(name).await?`, distinct items are
assumed, as before. The report says which: `psync-expand` prints `per-item targets checked at run
time`, or `per-item targets assumed distinct: the path ... depends on `path`, computed in the
body`. `#[psync::independent]` on the loop skips the check.

HTTP URLs and Redis keys computed from the item are checked the same way, with the rules of
[URLs and Redis keys](./schedule.md#urls-and-redis-keys): a PUT to `format!("/items/{id}")` per
item runs ahead when the ids differ. A file never overlaps a URL or a key; a URL and a key are
taken to overlap. Any other per-item target, such as a service object or an environment
variable, is still assumed to differ between items.

`tests/targets.rs` runs both cases. Without the check, a file named twice ends at `1`.

### Exercises

Each loop is `for name in names { .. }` in an async function with `dir: &Path`,
`dirs: &[PathBuf]` and `api: &Api`, marked `#[psync::graph(effects(read(locate)))]`. Predict the
`loop` line of the report, then check with `psync-expand`.

1. ```rust,ignore
   let path = dir.join(name);
   let old = tokio::fs::read_to_string(&path).await;
   tokio::fs::write(&path, old).await;
   ```
2. The same, with `let path = api.locate(name).await;`.
3. The same, with `let path = dirs[0].join(name);`.
4. ```rust,ignore
   let old = tokio::fs::read_to_string(dir.join(name)).await;
   tokio::fs::write(dir.join("total"), old).await;
   ```

<details>
<summary>Answers</summary>

1. ``prefetch [..], 16 at a time; per-item targets checked at run time``. The path is total and
   depends only on the item, so the generated code compares every item's path first, and runs
   the loop as written if two are the same file.
2. ``per-item targets assumed distinct: the path `& path` depends on `path`, computed in the body``.
   An awaited value cannot be computed ahead for every item, so psync falls back to assuming
   that different items name different files. Without `effects(read(locate))`, the undeclared call counts as
   a write to anything, and the loop is not prefetched: ``would write unknown (locate) in every iteration at once``.
3. The same message. `dirs[0]` is indexing, which may panic, so the `let` is not total, and `path`
   is not substituted. Evaluating it for an item the loop never reaches must not panic.
4. Not prefetched: ``write file `dir . join ("total")` (fs::write) vs read file `dir . join (name)` (fs::read_to_string), which every iteration performs``.
   Every iteration writes the same file, which may be one that another iteration's prefix reads
   (`name` could be `"total"`).

</details>

## Fission

`fission_with(head, label, attrs, pattern, body)`:

1. **First half:** every statement before the first await. A leading `if`/`match` whose branches
   await contributes only its condition, hoisted with `hoist::condition`. Any blocker refuses fission.
2. **Check:** the two halves must not touch the same carried state, unless the loop is
   `independent`. Per-iteration names may flow from the first half to the second.
3. **Carry:** the first half's bindings that the second half mentions, plus the pattern's bindings.
4. **Generate:**

   ```rust,ignore
   let __psync_first = {
       let mut __psync_v = ::psync::__private::Vec::new();
       '__psync_pre: <head> {
           <first half, with loop-ending exits recorded>
           __psync_v.push((<carried names>,));
       }
       __psync_v
   };
   <prefetched: for (<carried names>,) in __psync_first { <second half> }>
   <re-raise the first half's recorded exit>
   ```

The first half's exits are rewritten in *deferring* mode. An exit that ends the whole loop
(`return`, `?`, `break` to an outer loop) stops the first loop with a plain `break` and is recorded.
`continue` and `break` aimed at the loop itself stay as written. The second loop processes exactly
the items before the exit. The exit is then performed, as sequential code would after those items.

`while` loops use the same code with `head = while <cond>`. That is why they need `independent`: the
condition must be driven only by the first half, and tokens cannot show that.

## Flattening

```rust,ignore
for a in xs { for b in f(a) { body } }
// becomes
for (a, b) in IntoIterator::into_iter(xs).flat_map(move |a| {
    IntoIterator::into_iter(f(a)).map(move |__psync_inner| (a, __psync_inner))
}) { body }
```

This applies only when the outer body is exactly the inner loop, neither loop is labeled, `body`
has no `break` (which would end only the inner loop), and the outer pattern is a plain identifier.
`a` is copied into every pair, so it must be `Copy`. If it is not, the code fails to compile rather
than changing meaning.

## The proof map

A bounded loop is a **fold**: starting at state `s₀`, iteration `i` computes a prefix value
`vᵢ = f(i, sᵢ)` and applies the rest, `sᵢ₊₁ = g(i, vᵢ, sᵢ)`. Here the prefix is pure and total;
its value is saved separately from the state. Prefetching computes that value earlier. The
question is whether the saved value still equals `f(i, sᵢ)` when the rest uses it.

### The value that must stay equal

In `LoopLane.lean`, `Cfg` gives the prefix's read footprint `R` and the rest's write footprint
`W`, together with proofs that these footprints describe the functions. Its independence rule is

```text
for every 0 ≤ i < j < n: W(i) ∩ R(j) = ∅.
```

This includes adjacent items, but adjacent disjointness alone does not justify running *all*
prefixes ahead: rest 0 could write what prefix 2 reads without affecting prefix 1. The quantified
rule covers every earlier rest crossed by a later prefix.

The invariant before item `i` is: **every unused prefetched value equals the state's value at
use**. More precisely, for every `i ≤ j < n`, the buffer entry for `j` equals `f(j, state)`.
The induction has three parts:

1. **Initialize.** `Prefetched` requires every saved value to agree with the initial state.
2. **Use.** At `j = i`, substitute that equality: consuming the buffer performs exactly the
   sequential step. This is the lane's `step_ok`.
3. **Preserve.** The rest changes only `W(i)`. Later prefixes depend only on `R(j)`, which is
   disjoint from those writes. Their saved values therefore remain equal for the next step.

`loop_prefetch_correct` (LoopLane.lean:90) applies the family induction to obtain equal runs
from that initial buffer. Iterations at or beyond `n` are identity steps in this model.

For two items, suppose each prefix reads its item's immutable input (`10` and `20`), and each
rest adds the saved value to a separate total. Reading both inputs before either rest gives the
same total `30` as reading each just before use: updating the total changes neither input.
Change prefix 1 to read the total instead, initially `0`, and let rest 0 increment it. Prefix 1
now sees `1` sequentially but saves `0` if moved ahead. The concrete operation-model mutant
`prefetch_needs_independence` (Loops.lean:181) proves precisely this `0` versus `1` difference at
location 2. The value-buffer mutant is `lane_needs_indep` (LoopLane.lean:109).

### From rewrite checks to model premises

The operation model represents prefixes as operations that write their outputs into state.
Its independence relation excludes write/read conflicts **in both directions** and shared
writes. A single write/read test is therefore only part of its premise.

| Rewrite decision | Model premise it is intended to support | Exact result |
|---|---|---|
| Refusal 4: prefix writes a non-local path | Moving a later prefix must not overwrite an earlier rest's inputs or outputs; per-item outputs must also avoid other prefixes' footprints. This check is only part of establishing independence. | `prefetch_correct` (Loops.lean:127) requires independent prefix pairs and independent earlier-rest/later-prefix pairs. |
| Refusal 5: prefix reads carried state | An earlier rest must not write a later prefix's input; all earlier/later pairs matter. | `prefetch_seq` (Loops.lean:107) assumes independent earlier-rest/later-prefix pairs, for prefixes kept in order. |
| Fission: the halves do not touch the same carried state | With carried part `c`, prefix `p`, rest `r`, require independent pairs `pᵢ/cⱼ`, `rᵢ/cⱼ`, `rᵢ/pⱼ` for `i < j`, and independent prefix pairs. | `fission_correct` (Loops.lean:475) permits an interleaving of prefixes after the carried parts. |

For the same invariant expressed using operations, freshness means rerunning an unused prefix
changes nothing. `op_prefetch_correct` (LoopLane.lean:180) assumes that initial freshness;
`prefetched_init` (LoopLane.lean:196) establishes it after the prefix level, under pairwise prefix
independence and disjoint read/write footprints within each prefix.

These are conditional results about finite, total Lean models and declared footprints. The
checks above explain the intended connection, not a proof that token analysis finds all Rust
effects or that emitted Rust executes the model. Early exits require additional hypotheses;
stale-value recovery is a separate model below. See [What we proved](../safety/proved.md#loops-loopslean-loopregionlean-looplanelean-loopcertlean-streamedlean-streamlanelean-streamregionlean-parrestslean)
for the complete theorem map and [the guide](../guide/loops.md#why-the-overlap-preserves-the-loop)
for the schedule without the proof notation.

## Models of stale-prefetch recovery (not implemented)

The rewrite above refuses a loop whose prefix could read state an earlier body writes. It never
detects a stale prefetch at run time and re-runs the item. (`speculate` is different: it lets
writes run ahead past a possible early exit and never undoes them.) Lean models in `verify/`
study what recovery would need, as models only. `LoopRecover.lean` re-runs an item whose
prefetch went stale (`recover_correct`). `LoopBuffer.lean` keeps each pipelined item's writes in
its own layer, so a stale item drops its layer and every layer above it (`pipe_correct`). The
mutant `keep_layers_breaks` keeps those layers and gets 4 instead of 6. No Rust code implements
these models. Section 7b of `docs/research/2026-12-09-loops-chapter.md` in the repository traces
the mutant and lists what is not proved.

`LoopGuard.lean` uses *guard* in a different sense from `hoist_guard` and `invert_guard` above.
Those rewrite an `if` in the source. In the value-buffer model in `LoopGuard.lean`, a guard
recomputes the item's prefix value on the current state at use. It keeps the prefetched value
if the two agree, and uses the recomputed value otherwise. `guard_eq_spec` proves equality of
one guarded step and one specification step. `guarded_prefetch_correct` lifts that equality to
whole runs, for any buffer and any number of steps, without `indep` or `Prefetched` hypotheses.

`indep_silent` has different premises: the configuration `c : Cfg` includes the independence
rule, and the initial world `w` must satisfy `Prefetched c.n c.f w`: for every item `j < c.n`,
the buffered value equals its prefix's value in the initial state. Under those premises the
guard never fires at an item `i < c.n` along the unguarded model's run. Independence alone says
nothing about an initially incorrect buffer. `indep_via_guard` uses this result, with the guard
as a bridge, to prove that the unguarded model's run equals the specification's run for
`k ≤ c.n`.

The separate operation model represents disagreement as an `Exits.lean` exit. Its `guardX`
exits with `some i` exactly when rerunning the prefix would change the current state:
`(c.p i).run s ≠ s`. `guardX_silent_correct` proves agreement with the loop as written when
`k ≤ c.n` and sequential execution of the guarded items records no exit. It requires no
initial `Fresh` premise; it does not prove recovery after an exit.

So is a prefetch a speculation, committed only when its guard agrees? In this model, yes.
`exits_commit` (`Exits.lean`) drops the `SpecSafe` premise that `exits_restrict` needs; a fired
guard is never `SpecSafe`, because its rest still writes. Instead it checks the outcome. In the
recorded program `recProg`, each item writes its exit to its own slot, a location that no item's
op reads or writes; the theorem assumes this model, it does not check emitted code. Run the items in
any order `L` whose effect equals the recorded program's (`hL`). If every slot decodes to `none`,
then the state off the slots is the sequential run's, and that run records no exit.
`guard_exits_commit` (`LoopGuard.lean`) applies this to the guarded rests, which gives
`run (opSpec c) k s` for `k ≤ c.n`. If a slot holds `some i`, the run is discarded and
recovered (`LoopRecover.lean`). The mutant `exits_commit_needs_none_slots` meets every other premise
(`L` is the recorded program itself) but not silence: its replay fires, and location 0 differs. Limits: `hL` is an equality of runs, not a certificate
on `L`, and the macro still emits no guard.

The boundary is the code generator. The macro emits no guard. It relies
on the static refusals at the top of this chapter, and the Lean theorems are about models of the
rewrite, not about the Rust the macro prints. A guard that reruns the prefix also pays for the
read the prefetch was meant to hide. Section 7a of the research note models a cheaper guard
that compares a version stamp instead.

## A generated loop's early exit

The models above are hand-written. `verify/CharonReplayOwLoop.lean` checks the same guard idea
on a loop body that Charon generated from Rust. The Rust function `replay_ow` walks three slots.
At slot `i` it copies `val_i` into the output `s_i` while the flag `ok_i` is nonzero, and it
returns `val_j` at the first slot `j` whose flag is zero.

The model gives each slot a guard that is an `Exits.lean` exit. `guardedSlot k` exits with
payload `val_k` when `ok_k = 0`, and copies `val_k` into `s_k` only when `ok_k ≠ 0`. The copy
must be guarded because `seqX` runs a step's operation whether or not its exit fires.

- `guardedUpTo_prefix` (CharonReplayOwLoop.lean:91): for any slot count `n`, if the first zero
  flag is at `j < n`, the guarded run commits exactly the copies of the slots before `j` and
  exits with `val_j`.
- `replay_ow_seqX` (CharonReplayOwLoop.lean:205): Charon's generated body agrees with that run
  on the three output slots, the exit value and the return code.
- The mutant `unguarded_not_prefix` (CharonReplayOwLoop.lean:126) always copies. With
  `ok_0 = 0` and `val_0 = 1` it commits `s_0 = 1`, so the exit no longer leaves only the prefix.

Limits: the link to generated code covers the three slots Charon generated, not a symbolic slot
count, and it compares the output slots, the exit value and the return code, not all of memory.
Section 7e of `docs/research/2026-12-09-loops-chapter.md` gives the proofs.

## Exercises

Every function below carries `#[psync::graph(effects(read(get), write(delete)))]`, takes
`api: &Api` and `names: Vec<u64>`, and returns a `Result`. For each, say what the loop's prefix
holds, or why the loop is not prefetched, then check with `psync-expand` (the `loop` line of the
report, and the expanded code).

1. ```rust,ignore
   for name in names {
       let v = api.get(name).await?;
       api.delete(name).await?;
   }
   ```
   What changes with `#[psync::speculate]` on the loop?
2. ```rust,ignore
   let mut total = 0;
   for name in names {
       let v = api.get(name).await?;
       total += v;
   }
   ```
   And with `api.get(total)` instead of `api.get(name)`?
3. ```rust,ignore
   for name in names {
       if name % 2 == 0 {
           continue;
       }
       let v = api.get(name).await?;
       out.push(v);
   }
   ```
4. ```rust,ignore
   let mut next = 0;
   for name in names {
       let id = next + name;
       next += 1;
       let v = api.get(id).await?;
       out.push(v);
   }
   ```
5. ```rust,ignore
   for g in groups {
       for k in kinds(g) {
           let v = api.get(k).await?;
           out.push(v);
       }
   }
   ```
   with `groups: Vec<u64>`. What if `groups` were a `Vec<String>`?

<details>
<summary>Answers</summary>

1. `prefetch [v = get()?], 16 at a time`. The `delete` stays in the rest, in order. The loop
   terminates (`?`), and the delete writes outside the program, so refusal 1 keeps it out of the
   prefix: run ahead, item 3's delete could happen before item 2's `get` fails and ends the loop.
   With `#[psync::speculate]` on the loop, you accept that risk, and the report says
   `prefetch [v = get()?, delete()?], 16 at a time`.
2. `prefetch [v = get()?], 16 at a time`. `total` is carried, but only the rest touches it, and the
   rest runs item by item, in order. With `api.get(total)` the prefix would read carried state, so
   the loop is refused: ``reads `total`, which the loop body writes`` (refusal 5). Item 2's request
   needs item 1's sum, so there is nothing to run ahead.
3. `prefetch [__psync_g2 = get()], 16 at a time`. The `if .. { continue }` guard has a pure
   condition, so `invert_guard` turns the prefix into `let __psync_g2 = if name % 2 == 0 { None }
   else { Some(..) }`, where `Some` holds the request run as a chain. Skipped items send no
   request. A failed `get` is not raised in the prefix: its error is recorded in a slot and
   replayed in the rest, after the original guard, at the item where sequential code meets it.
4. Still `prefetch [v = get()?], 16 at a time`, but through fission: the expanded code has a
   `__psync_first` loop. `next` is carried, so a prefix that computed `id` itself would read it. The
   first loop runs every statement before the first await, item by item, computing `id` and
   advancing `next`. The second loop prefetches `get(id)` over the collected ids.
5. The loops are flattened into one loop over `(g, k)` pairs (`flat_map` in the expanded code), and
   that loop is prefetched: `prefetch [v = get()?], 16 at a time`. Every `get` of every group can
   be in flight together, up to the bound. With `Vec<String>`, `g` is copied into every pair, so
   the expansion fails to compile (`String` is not `Copy`) rather than changing what the loop
   means.

</details>

## What you can now decide yourself

- Whether a loop's prefix can run ahead: the five refusals, in order, say why not.
- Whether marking a loop `#[psync::independent]` is enough: it skips the checks on carried
  state, never the one on writes after the loop should have ended.
- Whether fission or flattening applies to a loop, and what each costs (a collected `Vec`, a
  `Copy` outer item).

## Where to start reading

- Randy Allen and Ken Kennedy, *Optimizing compilers for modern architectures: a dependence-based approach*, 2001: loop distribution and its legality.
- Todd Mowry, Angela Demke and Orran Krieger, *Automatic compiler-inserted I/O prefetching for out-of-core applications*, OSDI 1996: prefetching ahead of a loop.
- Lawrence Rauchwerger and David Padua, *The LRPD test: speculative run-time parallelization of loops with privatization and reduction parallelization*, PLDI 1995: checking at run time that iterations are independent.

Backward from the LRPD test to dependence tests; forward, citations of Rauchwerger and Padua that mention *speculative*. [The literature, mapped](../literature.md#speculation-and-external-synchrony) places this line among the others.
