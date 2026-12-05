# Rust → Charon → the MIR fragment of `verify/Footprint.lean`

```sh
# Charon: https://github.com/AeneasVerif/charon (built here with `nix build .#charon`)
cd scripts/charon/drain && charon cargo --preset=aeneas        # writes drain.llbc
python3 ../llbc2lean.py drain.llbc callers > ../../../verify/CharonDrain.lean
cd ../../../verify && lake build GeneratedCerts
```

`llbc2lean.py` translates every function of the crate into the fragment's `Stmt`, computes the
summaries as the least fixed point (as `psync-driver` does), and writes a certificate that runs
the calls of the named function in one level. Lean then decides, without trusting the script,
that the summaries pass the link check, that the certificate covers the footprints and that
`check` accepts it, and `mir_schedule_sound` applies. A crate whose calls share a place, or a
summary that forgets a write, is rejected by Lean.

Supported: integer locals and fields, `&mut` references to places (resolved as the borrow checker
names them), arithmetic, `if` with early returns, calls of the crate's functions with reference
arguments, recursion. Not supported (the script stops with an error): by-value arguments to the
crate's functions, loops, `dyn`, function pointers, calls of other body-less functions, and
unwinding.

## The driver fixture's certificates: `fixture2lean.py`

`fixture/` is `psync-check`'s fixture compiled as written: `as-written/` stands in for psync, with a
`#[psync::graph]` that only removes psync's statement attributes, so Charon sees the program in
order. `fixture2lean.py` reuses `llbc2lean.py`'s translation and ties psync's own certificates
`c31`, `c32` and `c35` (`stash_both`, `stash_same`, `stash_tail`) to the compiled statements of
their nodes, found by source line (`psync-cert --index`):

```sh
cd scripts/charon/fixture && charon cargo --preset=aeneas --start-from fixture::app::stash_both \
    --start-from fixture::app::stash_same --start-from fixture::app::stash_tail
cd ../../..
psync-cert --facts verify/facts.tsv --expect-unsafe psync-check/tests/fixtures/ --index index.json FILES... > verify/Certs.lean
psync-cert --index tokens-index.json FILES... > certs-tokens.lean      # the certificates without facts
python3 scripts/charon/fixture2lean.py scripts/charon/fixture/fixture.llbc index.json \
    verify/Certs.lean certs-tokens.lean c31 c32 c35 > verify/CharonFixture.lean
```

(`FILES` as in `scripts/certify.sh`.) Lean then decides `hindB` for each certificate as written.
A string constant as its own place is, for paths, the premise `files = "distinct"`; where
`psync-cert` refutes a certificate as built and proves its premise certificate, the script uses
the latter and says so: `c31_sound_if_files_distinct` and `c35_sound_if_files_distinct` are
`cert_schedule_sound` for the compiled code under the premise (`c31_rejected` and `c35_rejected`
without it). For `c32` the
certificate psync writes with the facts names `a.json` in both nodes, so `hindB` holds and `check`
refutes the schedule (`c32_rejected` in `Certs.lean`); the certificate from the tokens alone is
refuted by `hindB` (`c32_tokens_refuted`), since both compiled calls write `a.json`.

What it assumes, beyond `llbc2lean.py`: a string constant is a place of its own (one per text),
`fs::write(p, d)` writes the file `*p.0` and reads `*p` and `*d`, `AsRef::as_ref` is the identity on
the reference, `Result::and`, `Try::branch` and `from_residual` move values, and drops do nothing.
Built with Charon 0.1.330 (`cargo build --release` in Charon's `charon/`, toolchain from its
`rust-toolchain`; on NixOS, `LD_LIBRARY_PATH` needs the toolchain's `lib` and nix-ld's libraries).
If `Certs.lean` is regenerated with other numbering, regenerate `CharonFixture.lean` too: it names
the certificates.

## Real example functions with library specs: `erase.py` and `suite2lean.py`

`suite/` is graph_suite's `process_show_validators` (c46), `disable` (c47) and
`check_notifications_allowed` (c48) compiled with `async` erased: Charon does not translate
coroutines, and awaits only sequence a body. `erase.py` writes the function with `async` and
`.await` removed, on its own source lines, and the stand-ins for the library, as declarations, into
the crate `suite/stubs`: Charon translates no body of another crate, so each is body-less.
`suite/specs.txt` says what each does, in psync's spec form (`Client::set_account_data =
write(target = 0)`).

```sh
cd scripts/charon
python3 erase.py suite ../../examples/graph_suite/sequential_awaits.rs disable process_show_validators \
    check_notifications_allowed
cd suite && charon cargo --preset=aeneas --start-from suite::disable \
    --start-from suite::process_show_validators --start-from suite::check_notifications_allowed && cd ..   # writes suite.llbc
psync-cert --validated verify/validated.tsv --facts verify/facts.tsv --index index.json FILES... > /dev/null
python3 suite2lean.py suite/suite.llbc index.json ../../verify/Certs.lean suite/specs.txt c46 c47 c48 \
    > ../../verify/CharonSuite.lean
```

`suite2lean.py` reuses `fixture2lean.py`'s translation and adds the models it states in the
output: a call with a spec reads or writes the service's place for the target argument's text,
one character at a time, closed by an end mark when the text is a constant (two different keys
never overlap) and open for a `format!` prefix (it overlaps every key with that prefix); a node's
return writes its own exit slot, as psync's exits do; formatting reads its arguments; `Deref`,
`must_use` and `?` move values; a short list of library functions with no effect (`Vec::len`,
`ok`, `flatten`, `unwrap_or`, `==`, `!=`) read their arguments; indexing an array names the whole
array. `erase.py` also stubs free functions and blanks psync's hint attributes on their lines. Charon nests the rest of a block inside the arm of each `?` that
continues, so a node is cut by structure (its statements, at any depth, and the `match` right
after them), and a continuation copied into both arms of an `if let` is kept once. Lean decides
`c46_hindB`, `c47_hindB` and `c48_hindB`, and gives `c46_sound`, `c47_sound` and `c48_sound`. The red checks: with
`set_account_data = write` (no target), Lean refutes `c47_hindB`; with `get_vote_accounts = write`,
`c46_hindB`; with `read_block = write`, `c48_hindB`.

`loops/` does the same for loop certificates, graph_suite's `check_files_available` (l15) and
`infer_schema` (l16), with the synchronous helper `read_avro_schema` kept as written:

```sh
python3 erase.py loops ../../examples/graph_suite/loops.rs check_files_available read_avro_schema \
    infer_schema commit route_data
cd loops && charon cargo --preset=aeneas --start-from suite::check_files_available \
    --start-from suite::read_avro_schema --start-from suite::infer_schema --start-from suite::commit \
    --start-from suite::route_data && cd ..
SUITE_NAMESPACE=Loops python3 suite2lean.py loops/suite.llbc index.json ../../verify/Certs.lean \
    loops/specs.txt l15 l16 l17 l18 > ../../verify/CharonLoops.lean
```

For a loop id, `suite2lean.py` finds the compiled loop on the certificate's lines, its item (the
reference bound from `Some(..)` of what `Iterator::next` returned) and its collection (what
`into_iter` read), cuts the body into prefix and rest by the lines `psync-cert --index` records
(`prefix`), and takes the locals made live in the body as each item's own, with a slot of its own
for the item's exit. Lean decides `l15_loopHindB` and `l16_loopHindB` (`LoopFootprint.lean`) and
builds `l15_region` and `l16_region` from them and the certificates' checks. l16's rest pushes
into `schemas`, a vector outside the loop (`Vec::push` writes it), which is why it runs in item
order; its prefix reads only its own item and the store. The whole function is translated too, for its summary: a `loop` becomes a
`while` (`break` and `continue` end their branch), `next` reads and writes the iterator. `erase.py`
also copies the file's enums and structs with fields, with its `use std` imports, into the stubs.
The red checks: with `ObjectStore::head = write`, Lean refutes `l15_loopHindB`; with
`ObjectStore::get = write`, `l16_loopHindB`. (The generated theorems decide `loopHindK`, the keyed
check below, which is `loopHindB` when no key is the item.)

`commit` (l17) and `route_data` (l18) are erased and translated too (`erase.py ... commit
route_data`), with fission: for a loop psync split, `suite2lean.py` takes as the carried part the
body's lines before the prefix and, on the prefix's first line, the condition of an `if` whose
branch awaits (`published.insert(..)`), as `loops.rs` does. Each item writes the service at a key
that is the item itself (`put_blob(upload)`, `write_data(table_name, ..)`): in the loop's template
body that key is the mark `99999` (`(SVC, [svc, 99999])`), which item i's copy reads as its own key
(`LoopFootprint.lean`, `segK`), so two items' keys never meet while the whole service still
overlaps each. The function's summary keeps the whole service, and `prog_noKey` decides that no
summary uses the mark. Lean decides `loopHindK` for l15–l18 and builds `lN_region` for each. Red
checks: dropping the target (`put_blob = write`, `write_data = write`) refutes l17 and l18.

`late/` (zed's `fetch_extensions_from_blob_store`, l14) and `chains/` (neon's
`tenant_scan_remote_handler`, a loop in a loop: l12 inside, l13 outside) go the same way:

```sh
python3 erase.py late ../../examples/graph_suite/late_start.rs fetch_extensions_from_blob_store
python3 erase.py chains ../../examples/graph_suite/chains.rs run tenant_scan_remote_handler
(cd late && charon cargo --preset=aeneas --start-from suite::fetch_extensions_from_blob_store)
(cd chains && charon cargo --preset=aeneas --start-from suite::run --start-from suite::tenant_scan_remote_handler)
SUITE_NAMESPACE=Late python3 suite2lean.py late/suite.llbc index.json ../../verify/Certs.lean \
    late/specs.txt l14 > ../../verify/CharonLate.lean
SUITE_NAMESPACE=Chains python3 suite2lean.py chains/suite.llbc index.json ../../verify/Certs.lean \
    chains/specs.txt l11 l12 l13 > ../../verify/CharonChains.lean
```

They iterate owned vectors (`for key in keys`): the collection is the vector moved into
`into_iter`, and a loop's collection is the one the latest `into_iter` before it read. Charon gives
a loop statement no line, so a loop is dated by its `next()`, on the `for` line; a nested loop is
found inside its outer one, and a loop's own item is bound in its body outside any inner loop.
`Mode::is_queryable = pure` is a spec form for a function of its receiver and arguments that
touches nothing else. A closure passed to an iterator adapter (`filter(|m| ..)`), which the adapter's
model does not run, is left out (`.nop`), and the script checks that no translated body calls it.
Red checks: `get_manifest = write` refutes l14, `download_index_part = write` l12,
`list_remote_timelines = write` l13.

kube-rs's `Discovery::run` (l11) has a guard psync hoists: `if c { query_apis(..).await;
groups.insert(..) }` runs its condition and query ahead, and the insert stays behind. `psync-cert
--index` records such a guard's own lines (the condition's and the awaited statements'), not the
whole `if`'s, so the cut by line keeps the insert in the rest. With the whole `if` in the prefix, two
items' inserts into `groups` conflict and Lean refutes it. The cut keeps the query but not the `if`
around it, so the model runs the query for every item: more than the code does, which can only make
independence harder to prove. Red checks: `query_apis = write` and `is_queryable = write` refute l11.

`graph/` holds `tests/graph.rs`'s loops. Its stand-ins are private free functions, and one loop
is a method, so `erase.py` takes two more forms of name: `=Name` keeps a type, its `impl` blocks or
a constant as written, and `~name` makes a free `async fn` a stub from its signature.

```sh
python3 erase.py graph ../../tests/graph.rs fan_out let_else_and_continue run deduplicated \
    dedupe_then_upload take_then_write fill_pool guard_then_search nested tail_await_loop \
    =Error =T =Mode =Discovery '~io' '~record'
(cd graph && charon cargo --preset=aeneas)
SUITE_NAMESPACE=Graph python3 suite2lean.py graph/suite.llbc index.json ../../verify/Certs.lean \
    graph/specs.txt l1 l2 l3 l5 l6 l7 l8 l9 l10 > ../../verify/CharonGraph.lean
```

What it took:

- **Specs.** A free function is named alone (`io = read`). A read's result now comes from the
  service and from every argument (`io(T, value)` returns `value`). Before, it came from the
  service alone, which would miss a read of carried state passed as an argument; every generated
  file was regenerated and still proves.
- **Per-item locals.** A local is each item's own if it is made live in the body, or if nothing
  outside the loop names it and the body always writes it before reading it. Charon puts some
  temporaries' `StorageLive` before the loop. A call to the crate's own function adds the frame
  region (`999`), since a callee's locals are fresh on every call. A by-value argument to such a
  call is passed as the caller's place when the callee never writes, borrows mutably or moves
  out of that parameter.
- **Cuts finer than lines**, from `psync-cert --index`:
  - an inverted guard's condition and awaited lines (l8);
  - `prefix_cols`, the span with columns of an await hoisted out of a statement's operands. In
    `written += io(T, batch).await` (l6), the call is in the prefix and the `+=` in the rest.
    Charon's columns are 0-based like proc-macro2's, and erasing `.await` only shortens a span.
- **Translation.** Unsigned casts are `a % 2^w`. `/` and `%` are `Nat`'s, which go on where Rust
  panics on a zero divisor (more effects, never fewer). Constants are read as `0`, since they name
  no place.
- **Guards against a vacuous proof.** A prefix line inside a nested loop (l9: psync flattened two
  loops into one over pairs, which the per-item model of the outer loop does not describe) and an
  empty prefix are errors. The red check found l9: with `io = write`, l9 alone still "proved",
  because its prefix was empty.

- **A split `while` loop** (l7, `fill_pool`) has no item of its own. psync's first loop collects
  each iteration's carried binding (`guard`) into a vector, and the prefetched loop runs over its
  elements. So the item is that binding, the one body local the carried part wholly writes and
  the prefix reads, and it is element i of a pseudo-local, `99998`, standing for psync's vector.

- **A flattened loop** (l9, `nested`): psync rewrites `for a in xs { for b in f(a) { body } }` as
  one loop over the pairs, collected into a vector, and the index says so (`flattened`). The
  template is the inner loop's body. Its item `b` is pair n's, element n of a pseudo-local,
  `99997`, for psync's vector. The inner `for` line, which advances an iterator the loop over pairs
  does not have, is left out. The outer item `a`, the pair's other half, is not mapped, so an inner
  body that names it is refused.
- **Two more guards:** a prefix and a rest that share a line are an error. (Found while writing the
  above: a range cut wrongly put the prefix into the rest as well, and the proof still went
  through, so the guard is now there.)

Red check: `io = write` refutes all nine. l4 is refuted under the real specs, as it should be:
its items read the cache other items write.

Built with Charon 0.1.329. `fixture/` no longer builds as written (the hidden fixture's newer files
import `axum`), so `CharonFixture.lean` is regenerated only after fixing that.
