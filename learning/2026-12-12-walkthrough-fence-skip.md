# A block between the Rust and report blocks made the example check skip silently

## See it how it is

The new "Walk it yourself" section in `book/src/contributing/index.md` first put a shell
command between the Rust example and its `text` report. `scripts/check-book-examples.py`
pairs a Rust block only with a `text` block that comes directly after it. With a block in
between, the pair was skipped with no message, so the report could drift and the check would
still pass.

I was thinking about the reader: the command belongs next to the example, so it sat between
the two blocks. I moved the command inline so the Rust and report blocks are adjacent.

## See it better than it is

I should have run a mutant on the report before writing the section. Editing one report line
and expecting rc1 would have shown the skip at once. The checker counts matched examples, so
"27 of 27" hid that one pair was never compared. A count that drops would have been the
signal to look for.

## Make it how you see it

- Done: the command is inline; the mutant check on `[await]` to `[sync]` at line 86 gives
  rc1 and the clean tree gives `27 of 27 example reports match psync`, rc0.
- Open: have `check-book-examples.py` report every Rust block that has a `text` block
  nearby but not adjacent, so a skipped pair fails loudly. Not done in this change.
