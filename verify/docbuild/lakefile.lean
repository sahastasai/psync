import Lake
open Lake DSL

/-- Builds the HTML documentation of psync's proofs with doc-gen4 (theorem statements in LaTeX
render as math). Kept apart from `verify/`, which builds with no dependencies and no downloads.
Run: `lake update && lake build PsyncVerify:docs GeneratedCerts:docs`; output in `.lake/build/doc`. -/
package docbuild

require psync_verify from ".."
require «doc-gen4» from git "https://github.com/leanprover/doc-gen4" @ "v4.22.0"
/- doc-gen4 v4.22.0 inherits UnicodeBasic `main`, whose C tables (UnicodeCLib, since 75eb8b3) are
missing from the per-module dynlibs that `precompileModules` makes Lake 4.22 build, so loading them
fails with `undefined symbol: unicode_case_lookup`. Pin the last pure-Lean revision instead. -/
require UnicodeBasic from git "https://github.com/fgdorais/lean4-unicode-basic" @
  "782d3c34641a49dbbc5b568b3b5f1501cbb2082a"
