# A dependency's C object that Lake 4.22 leaves out of module dynlibs

## See it how it is

Sarasvati #1073: `scripts/build-site.sh` failed on a fresh `verify/docbuild/.lake`. Loading
UnicodeBasic's `TableLookup` module dynlib stopped with `undefined symbol: unicode_case_lookup`.
doc-gen4 v4.22.0 does not pin UnicodeBasic, so Lake took its `main`. Since commit 75eb8b3 that
package ships C tables (`UnicodeCLib`, through `moreLinkObjs`) and sets `precompileModules`, and the
per-module dynlibs that Lake 4.22 builds omit `moreLinkObjs`. #1045 worked around it with an
`LD_PRELOAD` of the native object. The fix pins, in the docbuild's root lakefile, the last
pure-Lean revision 782d3c34; the root's `require` wins over the inherited one.

## See it better than it is

An unpinned transitive dependency is a moving input: the build broke with no change of ours.
Reading the dependency's history for the commit that introduced the symbol found the cause
faster than probing the linker. A preload hides the gap; a pin removes it.

## Make it how you see it

`scripts/check-docbuild-pins.sh` checks that the lakefile pin and the manifest's
`rev`/`inputRev` agree and that the entry is not inherited; `build-site.sh` runs it before any
slow step. Pin every transitive git dependency a doc build relies on when its upstream moves.

**Tested (2026-12-12):** trs j261212040914975-796462-0 ran `scripts/build-site.sh` then
`scripts/check-api-links.sh` on a fresh `verify/docbuild/.lake` with no `LD_PRELOAD`: BUILD_RC=0,
UnicodeBasic checked out at 782d3c34, CHECK_RC=0 (0 unresolved `/api/` links). CI now runs
`check-docbuild-pins.sh` and rejects a planted drifted manifest.
