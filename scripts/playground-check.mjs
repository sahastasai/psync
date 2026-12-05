// Checks the book's playground: loads psync_play.wasm as the page does, runs every example of
// the page, and compares its timings with the ones the page promises.
//   bun scripts/playground-check.mjs path/to/psync_play.wasm     (or node)
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
const { psyncPlayground, PSYNC_PLAY_EXAMPLES } = require("../book/theme/playground-core.js");
const fs = require("fs");

const run = await psyncPlayground(fs.readFileSync(process.argv[2]));
let failed = 0;
for (const ex of PSYNC_PLAY_EXAMPLES) {
  const out = run(ex.source);
  const got = `${out.sequential_ms} -> ${out.predicted_ms} ms`;
  const want = `${ex.sequential_ms} -> ${ex.predicted_ms} ms`;
  const ok = out.error === "" && got === want && out.explain.includes("region");
  if (!ok) failed++;
  console.log(`${ok ? "ok  " : "FAIL"} ${ex.title}: ${got}${ok ? "" : ` (expected ${want}) ${out.error}`}`);
}
const bad = run("async fn f() { let x = ; }");
if (!bad.error.startsWith("line 1")) {
  failed++;
  console.log(`FAIL a syntax error names its line: ${JSON.stringify(bad.error)}`);
}
console.log(`${PSYNC_PLAY_EXAMPLES.length} example(s) and a syntax error checked, ${failed} failure(s)`);
process.exit(failed ? 1 : 0);
