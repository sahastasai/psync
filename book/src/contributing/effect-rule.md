# Adding an effect rule

An *effect rule* teaches psync what a call does to the outside world. There are two places for
rules, one for each half of psync, and a complete change usually touches both.

## Definitions

- An **effect rule** maps a call (by its tokens, or by its resolved callee) to the effects it
  has: domain, access and target.
- The **tokens** are what the macro sees: the call's path, method name and literal arguments.
- The **resolved callee** is the function rustc says a call reaches, as the driver sees it in
  MIR.
- A rule is **sound** when it never misses an effect the call can have. A rule that over-reports
  only costs concurrency.

## The two halves

| Where | Decides from | Used by |
|---|---|---|
| `psync-graph/src/effects.rs` | the call's **tokens**: path, method name, literal arguments | the macro, always |
| `psync-check/src/driver/analysis.rs`, `io_effect` and its neighbours | the **resolved callee path** in MIR, and constant arguments | `cargo psync check`, and the macro through facts |

If the two halves disagree, the danger is in the driver. Under `cargo psync build`, a compiler
fact *replaces* the macro's own guess for that call. So a driver rule that misses an effect the
macro would have seen makes psync less safe with facts than without them.

## The shape of a rule

Both halves describe an effect the same way: a **domain** (file system, network, environment,
process, output, a named service, or, in the driver only, hidden state in memory and observed
state), an **access** (read, write, or ordered write) and an optional **target** (a path or key
from a string literal, or, in the driver, what the caller passes). Two effects conflict when at
least one writes, the domains match, and the targets may name the same thing
(`psync_check::conflict`; see [Effects and summaries](../foundations/effects.md)). For files that
means the same file, not the same spelling: two literal paths may be one file through a
symlink. So the macro keeps an edge only where the texts already overlap (`"out"` and
`"out/a.txt"`: a directory includes the files under it), and puts two different literals side by
side behind a run-time check of the files' identity
([What identity changes](../internals/schedule.md#what-identity-changes)). Observed state never
conflicts.

## Worked example: file operations on two paths

This is a real change, made while this chapter was written.

**The bug.** The driver's `io_effect` recognizes `std::fs::copy` as a file write and takes the
target from the first argument:

```rust,ignore
std::fs::copy("draft.html", "site.html")    // driver said: write file "draft.html"
```

That is wrong twice over. `copy` *reads* its first path and *writes* its second. So a read of
`site.html` running at the same time was not reported as a conflict. With facts, the macro
would even schedule it concurrently. `rename`, `hard_link` and `symlink` had the same problem.
The macro's own rule in `effects.rs` already pushed a second write for these functions:

```rust,ignore
// `rename(from, to)`, `copy(from, to)`, `hard_link(src, dst)` also touch the second.
if kind == Kind::Write && c.args.len() >= 2
    && matches!(last.as_str(), "rename" | "copy" | "hard_link" | "symlink" | "soft_link")
{
    self.push(Domain::Fs, Kind::Write, target_of(c.args.iter().nth(1)), op, false);
}
```

**Step 1: write the failing test first.** Effects hidden in a callee are the driver's job, so
the test belongs in the driver's fixture, `psync-check/tests/fixtures/hidden/app/src/lib.rs`.
Choose names that are *not* verbs the macro knows (`grep` the verb lists in `effects.rs`).
Otherwise the macro orders the calls by itself, there is nothing concurrent left to check, and
the test proves nothing. `publish` is a known verb, so the fixture uses `promote`:

```rust,ignore
/// `fs::copy` writes its *second* path: `promote` writes `site.html`, which `read_site` reads.
async fn promote() -> std::io::Result<()> {
    std::fs::copy("draft.html", "site.html").map(|_| ())
}
async fn read_site() -> std::io::Result<usize> {
    Ok(std::fs::read("site.html")?.len())
}

#[graph(calls = read)]
pub async fn release() -> Result<usize, Error> {
    promote().await?;
    let n = read_site().await?;
    Ok(n)
}
```

Then, in `psync-check/tests/fixture.rs`, assert the new finding, raise the total, and add
`release` to the functions that facts must keep sequential:

```rust,ignore
assert!(
    app.findings.iter().any(|f| f.kind == "conflict"
        && f.function == "release"
        && f.message.contains("write file \"site.html\"")),
    "{:#?}", app.findings
);
```

Run `cargo test` in `psync-check/` and watch it fail.

**Step 2: the rule.** In `analysis.rs`, next to `io_effect`:

```rust,ignore
/// File operations on two paths, which write the second: the access to the first.
fn two_path_fs(name: &str) -> Option<Access> {
    match name {
        "copy" => Some(Access::Read),
        "rename" | "hard_link" | "symlink" | "soft_link" | "symlink_file" | "symlink_dir" => {
            Some(Access::Write)
        }
        _ => None,
    }
}
```

And where `call` applies `io_effect`, it records two effects for these functions, reading the
second constant argument with `string_constant`:

```rust,ignore
let second = (domain == Domain::Fs && keeps_target).then(|| two_path_fs(&name)).flatten();
match second {
    Some(first_access) => {
        let to = args.get(1).and_then(|a| self.string_constant(a));
        add(Domain::Fs, first_access, target);
        add(Domain::Fs, Access::Write, to);
    }
    None => add(domain, access, if keeps_target { target } else { None }),
}
```

Note two choices that keep the rule sound:

- **When unsure, write.** `hard_link` changes the original's link count and `symlink` may
  replace an existing link, so they count as writes on both paths. Only `copy`, which certainly
  does not change its source, gets a read.
- **A missing constant means "any file".** If the second argument is not a string literal, `to`
  is `None`, and the write conflicts with every file effect. If it is the caller's own
  parameter, the summary keeps it as `arg`, and each caller puts in what it passes; with the
  facts, the macro then compares the passed paths at run time.

**Step 3: run everything.** `cargo test` in `psync-check/` now passes, and `cargo psync fix` on
the fixture inserts one more hint. Then run `cargo psync check` on a real project (the
benchmark branches of kube-rs and DataFusion are what the book's numbers come from), because a new rule can
create warnings in code that was clean.

**Step 4: the book.** Say what changed where users will look for it. Here that is the list of
recognized operations in [Side effects](../safety/effects.md) and the fixture counts in
[Scheduling with compiler facts](../safety/facts.md). The fixture test reads that chapter's
counts and lists, and fails until they say what the fixture now gives.

## Other kinds of rules

| You want to | Change | Test with |
|---|---|---|
| a new **verb** (`refresh` reads) | `READ_VERBS` / `WRITE_VERBS` / `ORDERED_VERBS` in `effects.rs`; the driver reuses them via `psync_graph::verb_of` for other crates' APIs | a unit test in `effects.rs` (`report(..)`, assert the edge) |
| a new **I/O function of std or a runtime** | `io_effect` in `analysis.rs`, and the matching token rule in `effects.rs` | the fixture |
| a new **crate whose I/O is known by path** (like tokio's) | `IO_CRATES` in `analysis.rs` | the fixture, with that crate as a dependency |
| a new **barrier** (an await whose position matters) | `DELAY_AWAITS` / `GUARD_AWAITS` in `classify.rs` | a `tests/graph.rs` test that checks timing and order |
| a new **pure method** (may move freely) | `PURE_METHODS` in `access.rs` | a unit test asserting no edge |

Users can also extend the verbs without changing psync, with
`#[psync::graph(effects(read(..), write(..), ordered(..)))]`. A rule belongs in psync itself when
it holds for everyone who uses that API.

## Exercises

1. Predict psync's plan for this function: each statement's effects, the edges and the levels.
   Remember that a write waits for every earlier statement that may return early
   ([Early exits](../guide/exits.md)). If you have built psync, check with
   `psync-expand FILE LINE`; the answer can also be worked out from this chapter.

   ```rust,ignore
   #[psync::graph]
   async fn publish() -> std::io::Result<String> {
       tokio::fs::rename("draft.html", "site.html").await?;
       let old = tokio::fs::read_to_string("draft.html").await?;
       let page = tokio::fs::read_to_string("site.html").await?;
       let other = tokio::fs::read_to_string("about.html").await?;
       tokio::fs::remove_dir_all("cache").await?;
       let hit = tokio::fs::read_to_string("cache/index.json").await?;
       Ok(old + &page + &other + &hit)
   }
   ```

2. `remove_dir_all("cache")` and `read_to_string("cache/index.json")` name different strings,
   and so do the rename and `read_to_string("about.html")`. Why does psync order the first pair
   with an edge, and the second only at run time?
3. A contributor fixes the driver's `copy(from, to)` so that it reports only `write to`. Is the
   rule sound now? What would you ask them to add?

<details>
<summary>Answers</summary>

1. `rename` writes both paths: `write file "draft.html"; write file "site.html"`. The three
   reads read their file, `remove_dir_all` writes `"cache"`. Edges: the rename before each read
   of a path it writes (`n0 -> n1`, `n0 -> n2`); `remove_dir_all` after every earlier statement,
   with the reason "may exit before `fs::remove_dir_all` runs" (each `?` may return, and then
   the directory must not be gone); and the read of `cache/index.json` after it. Levels:
   level 0 runs `n0 || n3`, level 1 runs `n1 || n2`, and level 2 is one chain, `n4` then `n5`.
   The read of `about.html` is put beside the rename behind a run-time check: if
   `about.html` turns out to be the same file as `draft.html` or `site.html` (a link), it waits.
   psync's report ends with "targets compared at run time: 1 pair(s)" for it.
2. The texts of the first pair already overlap: a file target includes the files under it, and
   `cache` is a prefix of `cache/index.json` at a `/`. A run-time check would always wait, so it
   is a plain edge. The texts of the second pair differ, but two spellings may be one file
   through a link, so they run side by side and the generated code compares the files'
   identities before the read starts.
3. Not sound: `copy` reads `from`, and a concurrent write of `from` (say, a `rename` onto it)
   would change what is copied. The rule must report `read from` as well. Reporting `write from`
   instead would also be sound, only less concurrent.
</details>

## What you can now decide yourself

- Which half a rule belongs in: the macro for what tokens show, the driver for what only the
  resolved callee shows, and both when the macro can see it too.
- Whether a rule is sound: when unsure, it writes, and a target it cannot name is any target.
- Which test proves a rule: one that fails without it, with names the macro's verbs do not
  already order.

## Where to start reading

- John Lucassen and David Gifford, *Polymorphic effect systems*, POPL 1988: what an effect is.
- Ellen Arteca, Frank Tip and Max Schäfer, *Enabling additional parallelism in asynchronous JavaScript applications*, ECOOP 2021: an effect table, and its limits.
- Roy Fielding, Mark Nottingham and Julian Reschke (eds.), *HTTP Semantics*, RFC 9110, 2022: the semantics an HTTP rule encodes.

For a new service, read its consistency documentation first: what it promises decides the rule. [The literature, mapped](../literature.md#effect-systems) places this line among the others.
