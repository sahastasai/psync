# A link check must cover the whole page, not only the content region

## See it how it is

Book link checker `scripts/check-book-links.py` parsed only `<main>`. Links in the
sidebar, header and footer were never checked, so a broken link there passed the
gate. The fix (#1184, commit 6932161) scans the whole page. The 404 page's root
link `/` is exempt, because mdbook generates it and the page cannot know its depth.
Measured: links check rc0 across 65 pages with 0 broken; a planted broken link
outside `<main>` fails rc1; `check-book.sh` rc0 with 27/27 examples.

## See it better than it is

"The checker ran on the page" and "the checker saw every link on the page" are
different claims. Scoping a parser to the region that looks important turned an
unchecked region into a silent pass. The negative control that exposed it had to be
placed outside `<main>`, the place the old code never looked. A gate that narrows its
input should say what it skipped, or the skip should be tested.

## Make it how you see it

- The planted-link case stays in the verification list for this checker: a broken
  link placed in the sidebar must fail.
- Any future region filter in a book check needs a control outside that region.
- Not measured: whether every mdbook theme variant emits the same chrome. Only the
  current theme was checked.
