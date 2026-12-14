# A quoted-output gate must count what it checks (#1593)

## See it how it is
Tested: #1586 found that `foundations/dataflow.md` quotes what
`cargo run -p psync-graph --example dataflow` prints, but no check compared the two.
`scripts/check-book-outputs.py` now runs the example and requires each quoted `text` block to be an
in-order subsequence of the output. A block is matched to the output by its first line. The first
mutation run (trs `j261213233338267-1583227-0`) showed the hole in that rule: changing the first
line ("fixed point after 2 rounds" to "9 rounds") made the block stop matching, so it was skipped,
and the check still exited 0. The fix pins in `OUTPUTS` how many blocks quote each example. The
rerun (trs `j261214000110054-1767055-0`) gave clean 0, and each of three mutants (stale first line,
stale inner line, renamed headings) exit 1.

## See it better than it is
A gate that selects what it checks by matching the thing it checks can be dodged by the very
change it guards against. The mutation that breaks the selector should have been the first mutant,
not a surprise.

## Make it how you see it
- Every gate that filters its inputs reports how many it checked and fails if that number drops.
- Each new gate's mutants include one that breaks the selector, not only the content.
