# Side effects: files, network and processes

The analysis in [Reads and writes from tokens](../internals/access.md) sees the function's own
variables and fields. It cannot see the world outside the program. Take this function:

```rust,ignore
#[psync::graph]
async fn recreate(api: &Api, name: &str, obj: &Obj) -> Result<(), Error> {
    api.delete(name).await?;
    api.create(obj).await?;
    Ok(())
}
```

Neither statement writes a variable the other reads, and `api` is a shared `&` handle. Without
more information, psync would start the `create` before the `delete` finished, even though both act
on the same object on the server. It would also start the `create` when the `delete` fails, which
sequential code never does. The same goes for `fs::write("cfg.toml", ..)` followed by
`fs::read_to_string("cfg.toml")`: the file connects the two statements, but no variable does.

The effect analysis closes this gap. It gives every statement a list of **effects**, each one a
read or a write of a *target* in a *domain*. Statements whose effects conflict keep their order,
and a write never runs before an earlier statement that might leave.

## Definitions

- An **effect** is one thing a statement does outside the program: a read or a write of a
  **target** (a file path, a URL, a key, an object name) in a **domain** (files, the network, a
  service, processes, the environment, hidden state).
- Two effects **conflict** when they are in one domain, their targets may overlap, and at least
  one writes. A target psync cannot tell apart from another may overlap it.
- An **ordered write** must keep its place among the other operations on its resource, even
  against another ordered write.
- A call is **classified** when something says what it does: its verb, a spec, a declaration,
  or the compiler's facts. An **unclassified** call is an ordered write to anything.
- **Speculation** runs a statement before it is known that sequential code would reach it.
  psync speculates reads, and a write only where you say so (`#[psync::speculate]`).

## In numbers

| | |
|---|---|
| **23 of 89** | rewrites of real functions from the audit in which psync had run a write before an earlier exit, or reordered two operations on the same resource |
| **5** | of them need a one-line hint to rewrite at all (79 of 90 automatic and 10 with hints as of 2026-11-24, before verb-less calls were ordered; 1 is still impossible) |
| **11** | functions in the kube-rs and DataFusion benchmark patches; 9 generate identical code, and 2 now keep their writes in order |
| **2.79×** | `graph_suite` geometric mean since verb-less calls are ordered writes (2026-11-28), and psync's own loop join is not one of them (2026-12-03; 2.66× in between); 3.79× before that, and 3.82× before effects. 4 examples gained a `speculate` hint, and one keeps two uploads of the same file in order |

## Domains and targets

psync recognizes effects from the call itself. It sees tokens, not types, so it goes by paths and
names:

| Domain | Recognized from | Reads | Writes | Target |
|---|---|---|---|---|
| file | a path through `fs` (`std::fs::write`, `tokio::fs::read_to_string`), `File::create`/`File::open`, `OpenOptions`, `DirBuilder` | `read`, `read_to_string`, `read_dir`, `metadata`, `canonicalize`, `open`, ... | everything else (`write`, `create_dir_all`, `remove_file`, `rename`, `copy`, ...) | the path argument; `rename`/`copy` also the second |
| network | `TcpStream`, `UdpSocket`, `TcpListener`, `UnixStream`, `net::` | `connect`, `bind`, ... | `send_to`, `send`, `write`, `write_all` | the address |
| environment | `env::` | `env::var`, ... | `set_var`, `remove_var`, `set_current_dir` | the variable name |
| process | `Command::new`, `process::` | | always a write | conflicts with *every* domain (`cargo psync check`, which knows more, exempts a read of the environment) |
| SQL | an awaited chain with an SQL statement as a string literal: `sqlx::query("..")`, `sqlx::query!("..")`, `client.query("..", &[])`, `client.execute("..", &[])` | `SELECT`, `SHOW`, `EXPLAIN`, `VALUES`, and a `WITH` that only selects | every other statement (`INSERT`, `UPDATE`, `DELETE`, DDL, `BEGIN`, `SET`, ...), and reads that lock or write (`FOR UPDATE`, `INTO`, `nextval`, `EXPLAIN ANALYZE`) | none: an SQL write conflicts with every service call |
| HTTP | a `Method::X` argument (`client.request(Method::PUT, url)`, any path ending in `Method::X`) or a builder's `.method(Method::X)` / `.method("X")` | `GET`, `HEAD`, `OPTIONS`, `TRACE` (RFC 9110's *safe* methods) | every other method | the URL argument (`.uri(..)` or `.url(..)` for a builder), compared as a path; a `POST` or an unknown method may touch anything on the service; the receiver is the service |
| Redis | the `redis` crate's command methods (`con.hget(k, f)`, `con.lpush(q, x)`), and `redis::cmd("..")` with a literal command | `hget`, `mget`, `lrange`, `smembers`, `zrange`, `ttl`, ... | `hset`, `hdel`, `mset`, `sadd`, `zadd`, `get_del`, ...; list pushes and pops and stream appends are ordered; a `redis::cmd` psync cannot read | the key (the first argument, or the first `.arg(..)`) |
| service | any other **awaited** call | its name starts with a read verb: `get`, `list`, `head`, `fetch`, `query`, `describe`, ... | its name starts with a write verb: `create`, `put`, `post`, `patch`, `delete`, `upload`, `insert`, `update`, `commit`, ... | the receiver path (`api`, `self.s3`) is the domain; the verb's first argument is the target |

Some details:

- **The first verb in a method chain decides.** `client.get(url).header(..).send().await` reads.
  `s3.put_object().bucket(b).key(k).send().await` writes. A verb is the whole name or its first
  `_`-separated word, so `delete_namespaced_pod`, `put_blob` and `list_objects_v2` classify
  without any configuration.
- **Ordered verbs** (`send`, `append`, `push`, `publish`, `enqueue`, `emit`, `notify`, `ack`, ...)
  are writes whose relative order is observable. Two of them on one domain never reorder, whatever
  their targets.
- **Different receivers are different services.** `self.cache` and `self.db` do not conflict. An
  awaited *free* function (`delete_user(id).await`) reaches an unknown service, which may be behind
  any receiver. A receiver bound inside one statement (its own socket or client) is a different
  receiver from another statement's, even with the same name.
- **Plain synchronous calls count only when they reach a known domain.** `std::fs::write(..)` is a
  write. `map.get(k)` is not a service call, because it is not awaited.

- **An HTTP method decides.** `client.request(Method::GET, url).send().await` reads, although
  `send` is an ordered verb: the method says what the request does, RFC 9110 says GET, HEAD,
  OPTIONS and TRACE are *safe* (they do not change the server), and a write is everything else.
  Two `GET`s of one URL run together; a `GET` and a `PUT` of it keep their order; a `PUT` to
  another literal URL does not conflict. URLs compare as paths, so a `DELETE` of `https://h/a`
  keeps its order with a `GET` of `https://h/a/x`. A `POST` may do anything on the server, so it
  conflicts with every request to it (test `http_methods_decide_by_rfc_9110`). These are the rules
  of the HTTP specification in [What psync guarantees](world.md). Safe is a
  promise the server makes. A server that changes state on a `GET` (a counter, a lazy
  migration) breaks it. The method decides before any verb list, so `effects(write(..))` cannot
  override it; mark such a statement `#[psync::seq]`.
- **Redis commands are known by name.** The `redis` crate names its methods after the commands,
  and most command names are not verbs: `hget`, `zcard`, `lpush`. psync knows them (the list is on
  [Names psync knows](../reference/names.md#redis-effectsnamesrs)), matched before the verbs, because `get_del`
  deletes although its first word reads. `redis::cmd("HGET").arg(key)` is classified by its
  command, like an SQL statement, with the key as the target; `redis::cmd(name)` with a command
  psync cannot read is a write (test `redis_commands_classify`). In the audit this mattered.
  loco's `requeue` (web-34) removes a job from the processing set with `conn.srem(..)` after
  `job.to_json()?`. `srem` used to be unclassified, so a read, and psync ran it before the `?`:
  had serialization failed, the job would already have left the processing set, which sequential
  code never does. Now `srem` is a write and waits for the `?`; web-33 is the same shape with
  `zrem`.

- **SQL is decided by the statement.** `query` is a read verb, so until this rule
  `sqlx::query("DELETE FROM t").execute(db).await` counted as a read, and ran at the same time as a
  `SELECT` on the same table. Now the statement's first word decides, and the name of the method
  does not. A statement psync cannot read, in a call it knows runs SQL (`sqlx::query(&sql)`,
  `diesel::sql_query(s)`), may be anything, so it is a write. The database may be behind any
  receiver, and the statement's tables are not compared, so an SQL write is ordered with every
  service call around it (test `sql_statements_decide_read_or_write`).

  ```rust,ignore
  #[psync::graph]
  async fn purge(db: &Pool) -> Result<(), Error> {
      let old = sqlx::query("SELECT id FROM jobs WHERE done").fetch_all(db).await?;
      let n = sqlx::query("SELECT count(*) FROM jobs").fetch_one(db).await?;
      sqlx::query("DELETE FROM jobs WHERE done").execute(db).await?;
      Ok(())
  }
  ```

  ```text
    region 0:
      n0: old = fetch_all()? [await] {read service (sqlx::query: SELECT)}
      n1: n = fetch_one()? [await] {read service (sqlx::query: SELECT)}
      n2: execute()? [await] {write service (sqlx::query: DELETE)}
      n0 -> n2 (write service (sqlx::query: DELETE) vs read service (sqlx::query: SELECT))
      n1 -> n2 (write service (sqlx::query: DELETE) vs read service (sqlx::query: SELECT))
      level 0: n0 || n1
      level 1: n2
      relies on P11a for unnamed services (1 pair(s)): no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
  ```

  The two `SELECT`s run together, and the `DELETE` waits for both. (It would wait anyway, for
  their `?`s, but the `SELECT` edge is also the reason under `speculate`.)

The lists live in `psync-graph/src/effects/names.rs`.

## When two effects conflict

Two effects conflict when at least one writes, their domains may be the same, and their targets
may be the same. Targets are compared only as far as tokens allow:

- Two string literals are either equal or not: `"a.toml"` and `"b.toml"` differ. For files, a
  directory and the paths inside it overlap: `remove_dir_all("out")` conflicts with
  `read("out/a.txt")`.
- `format!("prefix{x}")` keeps its literal prefix. `format!("m.secret_storage.key.{id}")` cannot
  equal `"m.megolm_backup.v1"`, but may equal `"m.secret_storage.key.k1"`.
- Two `format!` strings whose placeholders are plain names or fields are compared piece by piece.
  `format!("{dir}/AppRun")` and `format!("{dir}/linuxdeploy")` agree up to `{dir}/` and then
  differ in their text, so they name different files. Within one region a name has one value
  (a statement that rebinds or changes it is ordered with both), so this is exact. They still
  conflict if they first differ at a placeholder (`{dir}` against `{other}`, which may hold the
  same text), if one is a directory of the other (`{dir}/a` and `{dir}/a/b`), if the format specs
  differ (`{dir:?}`), or if a placeholder is computed (`{}` of `self.base()`, which may return
  something new each call).
- A target that is just a name, `fs::write(&a, ..)`, takes the value of the block's latest
  `let a = ..;` before it, when that binding is not `mut` and its value is a literal, a
  `format!` or a join. `let a = dir.join("a.json")` names the file `{dir}/a.json`, the same
  template as `format!("{dir}/a.json")`. A join counts only when the name cannot be absolute:
  its text must start with a character other than `/` or `\`, and not with a drive letter such
  as `C:`, because `Path::join` with an absolute path replaces the base. The binding's value must
  not depend on a `mut` binding, and a later `let` of a name the value depends on forgets it.
- Anything else computed may be anything. Two such file paths can still run concurrently, in
  asynchronous code and on threads, and they are compared at run time
  ([Paths compared at run time](../internals/schedule.md#paths-compared-at-run-time)). So can two
  computed URLs of `Method::X` requests, and two computed keys of `redis::cmd(..)`
  ([URLs and Redis keys](../internals/schedule.md#urls-and-redis-keys)).

`Path::new(x)`, `PathBuf::from(x)` and the like name what `x` names, so
`Path::new(&format!("{dir}/one")).exists()` reads the file `{dir}/one`.

Like literals, templates compare paths as text. Two different names in one directory are taken to
be different files, even though a symbolic link could make them one.

`path.exists()`, `is_file()`, `metadata()` and the other methods of `std::path::Path` that read
the file system are file reads of the receiver. They are also kept as reads of a service named by
the receiver, in case the receiver is some other type with a method of that name. Until this
change they were only the service read, so in synchronous code `if !p.exists() { .. }` and a
later `fs::write(&p, ..)` could run at once (test `path_exists_reads_the_file_system`).

Reads never conflict with reads. Here is a read-check-recreate function:

```rust,ignore
#[psync::graph]
async fn replace(api: &Api, limits: &Limits, name: &str, obj: &Obj) -> Result<(), Error> {
    let old = api.get(name).await?;
    let quota = limits.get(obj.ns).await?;
    api.delete(name).await?;
    api.create(obj).await?;
    Ok(())
}
```

and what psync builds for it:

```text
  region 0:
    n0: old = get()? [await] {read `api` `name` (get)}
    n1: quota = get()? [await] {read `limits` `obj . ns` (get)}
    n2: delete()? [await] {write `api` `name` (delete)}
    n3: create()? [await] {write `api` `obj` (create)}
    n0 -> n2 (write `api` `name` (delete) vs read `api` `name` (get))
    n1 -> n2 (may exit before `delete` runs)
    n0 -> n3 (write `api` `obj` (create) vs read `api` `name` (get))
    n1 -> n3 (may exit before `create` runs)
    n2 -> n3 (write `api` `name` (delete) vs write `api` `obj` (create))
    level 0: n0 || n1
    level 1: n2
    level 2: n3
```

The two reads still overlap. The `delete` waits for both, and the `create` waits for the `delete`.

Files work the same way:

```text
  region 0:
    n0: fs::write()? [await] {write file "app/cfg.toml" (fs::write)}
    n1: cfg = fs::read_to_string()? [await] {read file "app/cfg.toml" (fs::read_to_string)}
    n2: readme = fs::read_to_string()? [await] {read file "README.md" (fs::read_to_string)}
    n0 -> n1 (write file "app/cfg.toml" (fs::write) vs read file "app/cfg.toml" (fs::read_to_string))
    level 0: n0->n1 || n2
```

## Writes are not speculated

[Early exits](../guide/exits.md) explained that psync may start an await before it knows whether an
earlier `?` leaves the function. For a read that is harmless. For a write it is not, because the
sequential program would not have written at all. So:

- **In a region**, a statement with a write effect waits for every earlier statement that may
  exit (``may exit before `delete` runs``).
- **In a loop**, prefetching starts the prefixes of later items before earlier items finish. In
  fact it runs *every* item's prefix, as [Runtime support](../internals/runtime.md) explains. If
  the body can end the loop (`?`, `return`, `break`, or a labeled `continue` to an outer loop),
  a prefix with a write is not prefetched:

  ```text
  loop `for f in files`: would write `store` `f` (upload) for later items before knowing whether an
  earlier item ends the loop (`#[psync::speculate]` allows it)
  ```

- **In fission**, the first part runs for every item before the rest runs for any item. So it may
  not contain writes when the body can end the loop.

## Writes across iterations

Prefetching also reorders iterations against each other: item 3's prefix may run before item 2's
rest. psync assumes that **targets computed from the loop item name different objects in
different iterations**. `store.upload(f)` for `f in files` touches a different object per item. A
target that does not mention the item, such as a literal, a field or an unknown free function, is
the same in every iteration:

- a prefetched write to such a target is refused (`would write ... in every iteration at once`);
- a prefetched read that conflicts with such a write elsewhere in the body is refused too.

If two items can name the same object, for example a list with duplicates, the assumption is
false. For files, psync checks it at run time. When every per-item path can be evaluated ahead
(`dir.join(name)`, `format!("{name}.json")`), the generated code compares the paths of all items
first and runs the loop as written if two items share a file that one of them writes
([Loop rewriting](../internals/loops.md#checking-per-item-files)). For other targets, or a path that
comes from awaited work, deduplicate first (the fission pattern from `jdx/mise` does exactly
this), or mark the loop `#[psync::seq]`.

## Hints and options

| Hint or option | Says | Effect |
|---|---|---|
| `#[psync::speculate]` on a statement or `for` loop | running these writes when sequential code would not have is harmless (idempotent uploads, cache fills, PUTs of the same value) | lifts the speculation rule only |
| `#[psync::graph(speculate)]` | the same, for the whole function | |
| `#[psync::independent]` on a statement | its effects commute with the statements around it (two writes to different objects through one client) | lifts effect conflicts for that statement; data dependencies stay |
| `#[psync::independent]` on a loop | iterations do not depend on each other | lifts the cross-iteration rules; the speculation rule stays |
| `#[psync::graph(effects(read(..), write(..), ordered(..)))]` | the listed names (whole names or first words) read, write, or write in order | extends the verb lists, for your own APIs |
| `#[psync::graph(strict)]` | unclassified awaited calls may do anything | the default since 2026-11-28; kept for clarity |
| `#[psync::graph(guess)]` | take unclassified calls for reads, as psync did before | an experiment: warns at every build |
| `#[psync::graph(calls = ..)]` | how the whole function's calls behave | see [Marking a whole function](#marking-a-whole-function) |

Hints are assertions. psync does not check them.

## Unclassified calls

An awaited call that nothing describes (no [spec](../guide/specs.md), no shipped rule, no
compiler fact, and no verb in its name), such as `client.request(req)` or `do_work(x)`, is
*unclassified*. It is an **ordered write to an unknown resource**: it conflicts with every effect
and never runs speculatively. `explain` lists every such call:

```text
  unclassified (ordered writes to anything): request
```

To get concurrency back, say what the call does: a [resource spec](../guide/specs.md), or
`effects(read(request))` on the function, or `calls = read` for all of them.

Until 2026-11-28 an unclassified call was assumed to *read*. That was unsound in a way the
[conflict rule's proof](../internals/soundness.md) makes precise: the proof needs every effect
marked "read" to change nothing, and a call that writes under a name without a verb broke it.
A check of psync's Redis table against Redis's own command flags found 55 such commands.

`#[psync::graph(guess)]` restores the old assumption, for experiments only. It prints a warning
at every build, because the schedule then rests on names.

### Verbs are still guesses

A name's *verb* (`get_user`, `delete_row`, `query`) still decides by default, and a verb can be
wrong too. Here is the case that is easiest to miss, from [Patterns](../guide/patterns.md): a
`&mut` handle that the tokens cannot see.

```rust,ignore
#[psync::graph]
pub async fn two_queries(pool: &mut Pool) -> u32 {
    let conn = pool.conn();          // a `&mut Conn`, but nothing in the tokens says so
    let a = conn.query(1).await;
    let b = conn.query(2).await;
    a + b
}
```

```text
  region 0:
    n0: conn = pool . conn ()
    n1: a = query() [await] {read `conn` `1` (query)}
    n2: b = query() [await] {read `conn` `2` (query)}
    n0 -> n1 (reads `conn`)
    n0 -> n2 (reads `conn`)
    level 0: n0
    level 1: n1 || n2
    relies on P11a for `conn`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
```

`query` is a read verb, so psync puts the two queries in one level, through one `&mut Conn`.
Here rustc catches it and rejects the generated code (`E0524`, see
[Patterns](../guide/patterns.md)). With a connection behind `&self` and interior mutability, it
would compile, and the two queries would interleave on one connection. Under `#[psync::graph(guess = none)]` a verb is only a
suggestion, and only a declaration removes order:

```rust,ignore
#[psync::graph(guess = none)]
pub async fn two_queries(pool: &mut Pool) -> u32 {
    let conn = pool.conn();
    let a = conn.query(1).await;
    let b = conn.query(2).await;
    a + b
}
```

```text
  region 0 (unchanged):
    n0: conn = pool . conn ()
    n1: a = query() [await] {write unknown (query)}
    n2: b = query() [await] {write unknown (query)}
    n0 -> n1 (reads `conn`)
    n0 -> n2 (reads `conn`)
    n1 -> n2 (write unknown (query) vs write unknown (query))
    level 0: n0->n1->n2
  unclassified (ordered writes to anything): query (looks like a read)
  to declare one: `"Type::method" = "read"` under `[spec]` in psync.toml, or `#[psync::spec(read)]` at its first use
```

`guess = none` is the planned default, once psync's own benchmarks declare their specs (today
they would lose every speedup: when the mean was 2.66×, it fell to 1.00× without declarations).

## Checked against a run

An effect list is a claim about what a statement may do. The graph suite tests the claim. Each of
its stand-ins for a real library logs what the call it replaces really does (a listing or a `GET`
reads, an upload or a `PUT` writes, an index build writes a local file), with the source line of
the call. After each example runs, as written and rewritten, every logged call must be allowed by
an effect psync lists for the innermost statement on that line: the same domain, the same call for
a service, a write where the run wrote, and a target that includes what was touched
(`psync_graph::touches`). The suite fails otherwise.

```text
footprints: 268 calls, 0 outside psync's effect list
```

The first run found one call outside its list. `connect` was a read verb, and sqlx's pool
`connect` starts a database session: the server's connection count changes, and another client
can see it. A read must change nothing (`reads_pure`, the premise of `conflict_sound` in
`verify/Conflict.lean`), so `connect` on a service client is now a write verb. `TcpStream::connect` keeps its own rule in the
network table above. The sqlx example keeps its speedup with `#[psync::speculate]` on the connect,
which is safe there because fission runs every early return of the loop before any connect.

What this does not check: the stand-ins are written from each library's documentation, so the
check is as good as that reading; and it sees only the calls a run makes, not every call a
statement could make.

## Marking a whole function

`calls = ..` says, for the whole function, what you know about its calls:

| Option | Unclassified calls | Statements' effects |
|---|---|---|
| none | ordered write to anything | ordered where they conflict |
| `calls = read` | read | ordered where they conflict |
| `calls = write` | write (the default, said explicitly) | ordered where they conflict |
| `calls = write_independent` | write: never run ahead of an earlier exit | commute: no effect order between statements |
| `calls = independent` | read | commute: no effect order between statements |

Calls that psync does classify keep their verb: under `calls = read`, `db.put(k).await` is still
a write. The `independent` forms put `#[psync::independent]` on every statement, so data
dependencies and the exit rule still hold. Only conflicts between effects are lifted.

`calls = write_independent` fits a function that sends unrelated writes, such as a handler that
notifies several systems. None of them may happen if an earlier step failed, but they need not
wait for each other. A write never runs ahead of an earlier exit, so this helps only when the
writes have no `?` between them. Check their results afterwards:

```rust,ignore
#[psync::graph(calls = write_independent)]
async fn on_signup(api: &Api, mail: &Mail, crm: &Crm, id: u64, email: &str) -> Result<(), Error> {
    api.check_quota(id).await?;
    let sent = mail.welcome(email).await;
    let tracked = crm.track(id).await;
    sent?;
    tracked?;
    Ok(())
}
```

`welcome` and `track` have no verb that psync knows. Here is what `psync-expand` prints for each
option:

| Option | Schedule |
|---|---|
| none, or `calls = write` | `n0`, then `n1`, then `n2 \|\| n3`, then `n4`: safe, and one call at a time |
| `guess` (the old default) | `level 0: n0 \|\| n1->n3 \|\| n2`: the email may go out although `check_quota` failed |
| `calls = write_independent` | `n0`, then `n1->n3 \|\| n2`, then `n4`: after the quota check, both at once |

With `mail.welcome(email).await?` on each line instead, every call would wait for the one
before it, because that one's `?` might leave.

The test `calls_marks_the_whole_function` in `psync-graph` checks every row of the table.

## What the audit found

Re-running psync over the 90 confirmed real-world findings showed the analysis at work.

**Five rewrites now need a hint:**
- `matrix-rust-sdk` `delete_all_known_secrets` and `mark_backup_as_enabled` write account data in
  a loop or one after another, behind `?`.
- `apache/iggy` `route_data` writes Iceberg tables in a loop behind `?`.
- `zed` `open` (file diff view) performs two `project.update(..)` calls.
- `zed` `get_git_committer` runs `git.run(..)` twice, and `run` counts as a write verb.

**Eighteen more** keep their concurrency but now order a write. Among them are deletes in
`neon`'s physical GC, `put`s in `delta-rs`, uploads in `mise` and GreptimeDB, `send_to_device` in
`matrix-rust-sdk`, `post_validator_voluntary_exit` in Lighthouse, `create_dir_all` in Quickwit, and
`shutdown` in DataFusion's writer orchestration.

Each of these 23 was a place where the earlier psync could perform a write the sequential program
would not have, or reorder two operations on one resource.

The analysis is also conservative where names mislead. DataFusion's
`ListingSchemaProvider::refresh` calls `self.factory.create(..)`, which builds a table provider in
memory. psync reads `create` as a write and no longer prefetches that loop. One line restores it:
`#[psync::speculate]` on the loop, or `effects(read(create))` on the function.

## Limits

This is still a token-level analysis:

- **Names can lie.** A `get` that writes is trusted as named (until `guess = none` is the
  default). An unclassified call is no longer trusted: it is an ordered write to anything.
  `strict` removes the second risk. Only types can remove the first (see the
  [roadmap](./roadmap.md)).
- **Aliasing outside the program is invisible, except for files.** Two receivers that reach the
  same server are treated as different. Files are compared by identity by default: a symlink or
  a hard link makes two paths one file at run time, and a pair the macro cannot compare stays in
  order ([Owned files](../internals/schedule.md#owned-files-files-not-spellings)). Under
  `path_text`, two spellings are two files.
- **Callees are opaque to the macro.** An awaited call to your own helper is classified by the
  helper's name, not by what its body does. [`cargo psync check`](./check.md) reads the bodies and
  reports where that guess was wrong.
- **Panics are not exits, from tokens alone.** The macro cannot tell which calls may panic, so
  a write may still run ahead of an earlier call that panics. The compiler can:
  [`cargo psync check`](./check.md) reports such a write, and with
  [compiler facts](./facts.md) the macro keeps it in order.

## Prior work and novelty

| Work | What it does | How psync differs |
|---|---|---|
| ReSynchronizer (ECOOP 2021, Table 1) | Models the file system and the network as one pseudo-variable each; `exec`, `spawn` and `eval` touch everything. | psync's effects have *targets*: a path, a URL, a key. A file read waits only for writes that may touch the same file, not for every file write. |
| Deterministic Parallel Java (OOPSLA 2009) | Methods declare reads and writes of nested regions, and the compiler checks that parallel tasks do not interfere. Regions nest, and overlap by prefix. | psync infers its effects instead of asking for annotations, and its places (`w/fs/t/<path>`, see [Certified schedules](./certificates.md)) resemble DPJ's region paths: nested, overlapping by prefix, here for files, URLs and keys. |
| Quasi-Static Scheduling for Safe Futures (PPoPP 2008) | Inserts barriers where a static alias analysis cannot rule out a conflict between futures. | psync's gates compare the *values* at run time (paths, and now file identity: device and inode), for resources outside the program. |
| Commutativity analysis (Rinard and Diniz, 1997) | Proves that in-memory operations commute, by symbolic execution. | psync takes commutativity of outside services as a *specification* ([The outside world](./world.md)). |

## Exercises

Predict the edges, then check with `psync-expand FILE LINE`.

1. ```rust,ignore
   async fn f1() -> std::io::Result<()> {
       tokio::fs::remove_dir_all("out").await?;
       let a = tokio::fs::read("out/a.txt").await?;
       let b = tokio::fs::read("cfg.toml").await?;
       Ok(())
   }
   ```
2. ```rust,ignore
   async fn f2(client: &Client, id: &str) -> Result<(), Error> {
       let backup = client.get_account_data("m.megolm_backup.v1").await;
       client.put_account_data(format!("m.secret_storage.key.{id}"), "{}").await;
       let key = client.get_account_data("m.secret_storage.key.k1").await;
       Ok(())
   }
   ```
3. ```rust,ignore
   async fn f3(&self, id: u64) -> Result<(), Error> {
       let user = self.db.get_user(id).await?;
       self.cache.put(id, &user).await;
       let other = self.db.get_user(id + 1).await?;
       delete_user(id).await;
       let again = self.db.get_user(id).await?;
       Ok(())
   }
   ```
   Why does `delete_user` conflict with both `get_user(id)` and `get_user(id + 1)`?
4. ```rust,ignore
   async fn f4(api: &Api) -> Result<(), Error> {
       let cfg = api.get_config("main").await;
       let out = tokio::process::Command::new("ls").output().await;
       let home = std::env::var("HOME");
       let more = api.get_config("other").await;
       Ok(())
   }
   ```
5. ```rust,ignore
   async fn f5(c: &Client) -> Result<(), Error> {
       let a = c.request(Method::GET, "https://h/users/1").send().await?;
       let b = c.request(Method::GET, "https://h/users/2").send().await?;
       c.request(Method::DELETE, "https://h/users/2").send().await?;
       let d = c.request(Method::GET, "https://h/groups").send().await?;
       c.request(Method::POST, "https://h/audit").send().await?;
       Ok(())
   }
   ```
   Which requests run together? Why does the `POST` wait for every other request, even the
   `GET` of `/groups`?

<details>
<summary>Answers</summary>

1. One edge, ``n0 -> n1 (write file "out" (fs::remove_dir_all) vs read file "out/a.txt" (fs::read))``:
   a directory contains the paths inside it. `cfg.toml` is neither, so the level is
   `n0->n1 || n2`. The reads may run before `remove_dir_all` returns, because reads are not
   held back by an earlier `?`.
2. Only `n1 -> n2`. The template `m.secret_storage.key.{id}` keeps its literal prefix, so it cannot
   be `m.megolm_backup.v1`, but it may be `m.secret_storage.key.k1`. The level is `n0 || n1->n2`.
3. Three edges into `delete_user` (`n3`), from `n0`, `n1` and `n2`, and one out of it, to
   `again`. An awaited free function
   reaches an unknown service (``write service `id` (delete_user)``), which may be behind any
   receiver. Its target `id` is computed, and so are `id` and `id + 1`, which tokens cannot tell
   apart, so it conflicts with every read and write around it. The
   `cache.put` waits for `user` (data). Nothing else runs together either: every call takes `id`
   by value, and tokens cannot tell that a `u64` is `Copy`, so each use of `id` waits for the one
   before it (``n0 -> n2 (moves `id`)``). No level holds two chains, so the function comes out as
   written: `region 0 (unchanged)`, one statement per level.
4. A process conflicts with every domain: it could read or write anything. So
   `n0 -> n1`, `n1 -> n2` and `n1 -> n3`. The levels are `n0->n1`, then `n2`, then `n3`:
   `env::var` never waits, so it runs as written in a level of its own
   ([Concepts](../guide/concepts.md)), and no level holds two chains: `region 0 (unchanged)`. The two
   `get_config` reads would have run together without the command. (`cargo psync check` knows
   more, and lets the environment read through.)
5. The three `GET`s run together (`level 0: n0 || n1 || n3`): safe methods only read. The
   `DELETE` waits for the `GET` of the same URL (a conflict) and for the first `GET`'s `?` (a
   write may not run before an earlier exit). The `POST` comes last: RFC 9110 lets a `POST` do
   anything the server decides, so its target is the whole service `c`, and it conflicts with
   every request there, `/groups` included. Levels: `n0 || n1 || n3`, then `n2`, then `n4`.
   (Check with `psync-expand`.)

</details>

## What you can now decide yourself

- Whether two calls with no variable in common must stay ordered: their effects conflict.
- What psync takes an unrecognized call for (an ordered write to anything), and which
  declaration changes that (`effects(..)`, `calls = ..`, a spec).
- Whether a write may run before an earlier exit: never, unless it is marked `speculate`.

## Where to start reading

- John Lucassen and David Gifford, *Polymorphic effect systems*, POPL 1988: effects as types.
- Robert Bocchino et al., *A type and effect system for deterministic parallel Java*, OOPSLA 2009: effects on regions, checked.
- Armand Navabi, Xiangyu Zhang and Suresh Jagannathan, *Quasi-static scheduling for safe futures*, PPoPP 2008: barriers from alias analysis, for futures.
- Ellen Arteca, Frank Tip and Max Schäfer, *Enabling additional parallelism in asynchronous JavaScript applications*, ECOOP 2021: an effect table for file and network calls.

Backward from DPJ to Lucassen and Gifford; forward, papers citing ReSynchronizer that mention *side effects*. [The literature, mapped](../literature.md#effect-systems) places this line among the others.
