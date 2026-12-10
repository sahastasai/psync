# API reference (Rustdoc)

## Definitions

- **Rustdoc** is the documentation `cargo doc` generates from a crate's doc comments.
- **doc-gen4** does the same for Lean: one page per module, one entry per theorem.
- **Private items** are documented here too (`--document-private-items`), because contributors
  read them.

## The crates

The Rustdoc of every crate is published next to this book, generated from the source on each
deploy. It includes the internals: private modules and functions are documented too, because
contributors read them.

| Crate | What it holds |
|---|---|
| [psync](../api/psync/index.html) | `#[psync::graph]` and the hints, the executors (`Executor`, `MultiExecutor`), `yield_now`, and runtime support for generated code |
| [psync-macros](../api/psync_macros/index.html) | the attribute entry points |
| [psync-graph](../api/psync_graph/index.html) | the analysis and code generation: classification, access paths, effects, facts, hoisting, scheduling, loops, exits |
| [psync-check](../api/check/psync_check/index.html) | the effect model, summary files, the link step, facts for the macro |
| [psync-driver](../api/check/psync_driver/index.html) | the rustc driver: MIR summaries and the checks |
| [cargo-psync](../api/check/cargo_psync/index.html) | `cargo psync check`, `build`, `fix`, `summaries`, `pdg` |
| [Lean proofs](../api/lean/index.html) (doc-gen4) | every theorem of `verify/`, each with its statement in mathematical notation: [Schedule](../api/lean/Schedule.html), [World](../api/lean/World.html), [Cert](../api/lean/Cert.html), [Footprint](../api/lean/Footprint.html), [Certs](../api/lean/Certs.html), [Tutorial](../api/lean/Tutorial.html) |

The [index page](../api/index.html) links them all. To build the site yourself:
`scripts/build-site.sh`. It builds the book, runs `cargo doc --document-private-items` for the
workspace and for `psync-check` (with its pinned nightly), and runs doc-gen4 on the Lean proofs
(`verify/docbuild`, which keeps `verify/` itself free of dependencies).

In the proofs, every theorem's documentation begins with its statement in LaTeX, so the HTML shows
the mathematics first and the Lean code second. New theorems follow the same convention.

## What you can now decide yourself

- Where a type, function or theorem is documented: under the crate, or the Lean module, that
  holds it.
- How to build the API pages yourself: `scripts/build-site.sh`.

## Where to start reading

- Robert Halstead, *Multilisp: a language for concurrent symbolic computation*, ACM TOPLAS, 1985: futures.
- Barbara Liskov and Liuba Shrira, *Promises: linguistic support for efficient asynchronous procedure calls in distributed systems*, PLDI 1988: asynchronous calls.

This is a reference page; the literature behind the API is under Futures and async. [The literature, mapped](../literature.md#futures-and-async) places this line among the others.
