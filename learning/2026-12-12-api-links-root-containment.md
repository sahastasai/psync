# A link checker must confine targets to the deployed root

## See it how it is

Sarasvati #1157 asked whether `scripts/check-api-links.sh` only accepts files that
are part of the site. It did not: both parts resolved a href with `normpath` and then
called `isfile`. A `..` that climbed out of the root, or a symlink pointing outside,
passed whenever the outside file existed (tested: 5 false accepts in 8 repro cases).
The real build had no such links (measured: 0 escapes in 143426 hrefs), so the gap
was latent. Sarasvati #1162 fixed it: a target counts only if its `realpath` lies
inside `realpath(root)` (`os.path.commonpath`), in both parts.

## See it better than it is

"The file exists" and "the file is on the site" are different predicates. The checker
took the first for the second. The earlier negative case (a link above the root) passed
only because nothing existed there. A negative control should make the wrong predicate
true and the right one false: put a real file above the root.

## Make it how you see it

`scripts/test-check-api-links.sh` now builds that file and both symlink escapes. It
also has an in-root symlink and `..` control that must still resolve. The old checker
fails the new cases; the new one passes all 18. These are tests, not proofs. How
Wrangler treats symlinks at deploy time was not measured.
