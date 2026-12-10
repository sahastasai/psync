# Playground

Write an async function below and see what psync does with it, as you type. The page runs psync
itself, the same analysis `#[psync::graph]` runs while your crate compiles, compiled to
WebAssembly. Nothing is sent anywhere.

Your code is not run, so it says what each wait costs, in comments:

- an awaited line costs the milliseconds in its comment, `// 120 ms`, or 100 ms without one;
- a `for` loop runs as many times as its comment says, `// 5 items`, or 3 times without one;
- a line whose comment says `not taken` does not run, like a branch the run skips.

From those costs the page works out one run of the function as written, and the same run under
psync's schedule. It does this the way [Predicting the speedup](./guide/predicting.md) does from a
measured trace. Calls psync cannot classify are ordered writes to anything, as in a real build,
so the examples declare which calls only read: `effects(read(user, ..))`.

<div id="psync-playground">
<select class="pp-examples" aria-label="Examples"></select>
<textarea class="pp-source" spellcheck="false" aria-label="Your function"></textarea>
<p class="pp-status" role="status">Loading psync…</p>
<div class="pp-results">
<div class="pp-timings"></div>
<p>Each level of the graph takes as long as its slowest chain, the <strong>critical path</strong>:</p>
<ul class="pp-levels"></ul>
<p>psync's dependence graph, as <code>#[psync::graph(explain)]</code> prints it:</p>
<pre class="pp-explain"></pre>
<p>The code psync generates:</p>
<pre class="pp-expanded"></pre>
</div>
</div>

## Exercises

Each starts from one of the examples. Check your answer in the playground.

1. In `header`, add `not taken` to the comment on the `posts` line, as for a visitor who is not
   signed in. What do the two timings become, and why does psync no longer help?
2. In `profile_page`, make `avatar` take 90 ms. Which lines set the level now, and what is the
   prediction?
3. In `friend_names`, add `bound = 2` to the attribute. Predict the time before you look.
4. `visit` gains nothing. Find out why from the graph, then add one declaration to the attribute
   that lets `posts` run beside the other two calls. Why is that declaration safe here?

<details>
<summary>Answers</summary>

1. 100 ms as written and 100 ms with psync. Without `posts`, the run is `user` then `avatar`, and
   `avatar` needs the user's URL. A chain of two dependent calls has nothing to overlap.
2. Lines 3 → 5, `user` then `avatar`: 40 + 90 = 130 ms, against 330 ms as written. `posts`
   (120 ms) no longer sets the level, so making it faster would not help at all.
3. 200 ms: `friends` takes 80 ms, then five requests of 40 ms run two at a time, in three rounds
   (40 + 40 + 40). With the default bound of 16, all five run at once: 80 + 40 = 120 ms.
4. psync cannot classify `record_visit`, so it is an ordered write to anything (the report lists
   it under `unclassified`). `posts` has to wait for it. Declare it a write:
   `effects(read(user, posts), write(record_visit))`. Now it writes `log`, which `posts` does not
   touch, so `posts` runs beside `user` → `record_visit`: 120 ms. It is safe only if
   `record_visit` really touches nothing `posts` reads. That is the claim the declaration makes,
   and psync takes your word for it.

</details>

## How it works

The crate `psync-play` wraps `psync-graph` for the browser. It parses your text with `syn`,
rewrites the first function (the first one with `#[psync::graph]`, if any has it) with the same
`transform_fn` the attribute calls, and returns JSON. The page talks to it through four plain
functions, so no JavaScript bindings generator is needed: `play_alloc` for the input, `play`, and
then `play_len` and `play_free` for the output. `scripts/playground-check.mjs` loads the module the
same way and checks every example on this page against the timings it promises. CI runs it.

The model leaves things out. Every call on a path runs once, in order: there is no retry, no
timeout, and no server that slows down under load. Only `for` loops repeat. Your code is never
type-checked, so psync sees only names and syntax. So does the attribute: macros run before types
are known. A build
with [`cargo psync`](./safety/check.md) knows more.
