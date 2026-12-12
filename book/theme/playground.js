// The playground page (book/src/playground.md): edit a function, see what psync does with it.
// Loads playground/psync_play.wasm, built by scripts/build-site.sh, through playground-core.js.
"use strict";
(function () {
  const root = document.getElementById("psync-playground");
  if (!root) return;
  const $ = (sel) => root.querySelector(sel);
  const picker = $(".pp-examples");
  const editor = $(".pp-source");
  const status = $(".pp-status");

  PSYNC_PLAY_EXAMPLES.forEach((ex, i) => picker.add(new Option(ex.title, String(i))));
  picker.addEventListener("change", () => {
    editor.value = PSYNC_PLAY_EXAMPLES[Number(picker.value)].source;
    update();
  });
  editor.value = PSYNC_PLAY_EXAMPLES[0].source;

  let run = null;
  const base = typeof path_to_root === "string" ? path_to_root : "";
  fetch(base + "playground/psync_play.wasm")
    .then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(new Error(`HTTP ${r.status}`))))
    .then(psyncPlayground)
    .then((f) => {
      run = f;
      update();
    })
    .catch((e) => {
      status.textContent =
        `The playground could not load psync (${e.message}). ` +
        "Locally, build it with scripts/build-site.sh.";
    });

  let timer = 0;
  editor.addEventListener("input", () => {
    clearTimeout(timer);
    timer = setTimeout(update, 250);
  });

  function bar(label, ms, max, kind) {
    const row = document.createElement("div");
    row.className = "pp-bar " + kind;
    const fill = document.createElement("span");
    fill.style.width = (max ? (100 * ms) / max : 0) + "%";
    row.append(fill, document.createTextNode(`${label}: ${ms} ms`));
    return row;
  }

  function update() {
    if (!run) return;
    const out = run(editor.value);
    if (out.error) {
      status.textContent = out.error;
      root.classList.add("pp-has-error");
      return;
    }
    root.classList.remove("pp-has-error");
    status.textContent =
      out.predicted_ms < out.sequential_ms
        ? `${out.function}: ${(out.sequential_ms / out.predicted_ms).toFixed(2)}× faster ` +
          "with psync, on this simulated run."
        : `${out.function}: no faster with psync. Nothing on this run can overlap; ` +
          "the graph below says what holds each call back.";
    const timings = $(".pp-timings");
    const max = Math.max(out.sequential_ms, out.predicted_ms);
    timings.replaceChildren(
      bar("as written", out.sequential_ms, max, "pp-seq"),
      bar("with psync", out.predicted_ms, max, "pp-psync"),
    );
    const chains = $(".pp-levels");
    chains.replaceChildren(
      ...out.levels.flatMap((levels, r) =>
        levels.map((l, k) => {
          const li = document.createElement("li");
          li.textContent =
            `region ${r}, level ${k}: ${l.ms} ms, set by line` +
            `${l.lines.length > 1 ? "s" : ""} ${l.lines.join(" → ")}`;
          return li;
        }),
      ),
    );
    $(".pp-explain").textContent = out.explain;
    $(".pp-expanded").textContent = out.expanded;
  }
})();
