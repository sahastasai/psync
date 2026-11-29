// Quizzes for the psync book, with no preprocessor: each ```quiz block becomes a widget.
//
// The block's format, readable as plain text when this script does not run:
//
//   ? The question. `code` and **bold** work.
//   + A right answer (one or more).
//   - A wrong answer.
//   > Why: shown once the reader has answered.
//
// A question with one `+` is single choice; with several, the reader picks all that apply.
// A blank line or the next `?` starts the next question.
(function () {
  "use strict";

  function escape(s) {
    return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  }

  // Inline markup: `code`, **bold**, *italic*.
  function inline(s) {
    return escape(s)
      .replace(/`([^`]+)`/g, "<code>$1</code>")
      .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
      .replace(/\*([^*]+)\*/g, "<em>$1</em>");
  }

  function parse(text) {
    const questions = [];
    let q = null;
    for (const raw of text.split("\n")) {
      const line = raw.trim();
      const tag = line[0];
      const rest = line.slice(1).trim();
      if (tag === "?") {
        q = { prompt: rest, options: [], why: "" };
        questions.push(q);
      } else if (q && (tag === "+" || tag === "-")) {
        q.options.push({ text: rest, right: tag === "+" });
      } else if (q && tag === ">") {
        q.why += (q.why ? " " : "") + rest;
      } else if (q && line && q.options.length === 0) {
        q.prompt += " " + line; // a question continued on the next line
      }
    }
    return questions.filter((q) => q.options.some((o) => o.right));
  }

  let counter = 0;

  function render(q, number) {
    const multi = q.options.filter((o) => o.right).length > 1;
    const name = "psync-quiz-" + counter++;
    const box = document.createElement("fieldset");
    box.className = "psync-quiz";
    let html = `<legend>Question ${number}</legend><p>${inline(q.prompt)}</p>`;
    if (multi) html += `<p class="psync-quiz-hint">Pick every answer that applies.</p>`;
    html += q.options
      .map(
        (o, i) =>
          `<label class="psync-quiz-option"><input type="${multi ? "checkbox" : "radio"}"` +
          ` name="${name}" value="${i}"> <span>${inline(o.text)}</span></label>`
      )
      .join("");
    html += `<button type="button">Check</button><div class="psync-quiz-result" aria-live="polite"></div>`;
    box.innerHTML = html;
    const button = box.querySelector("button");
    const result = box.querySelector(".psync-quiz-result");
    button.addEventListener("click", () => {
      const inputs = [...box.querySelectorAll("input")];
      if (!inputs.some((i) => i.checked)) {
        result.textContent = "Pick an answer first.";
        return;
      }
      const correct = inputs.every((input, i) => input.checked === q.options[i].right);
      inputs.forEach((input, i) => {
        const label = input.closest("label");
        label.classList.toggle("psync-quiz-right", q.options[i].right);
        label.classList.toggle("psync-quiz-wrong", input.checked && !q.options[i].right);
      });
      result.className = "psync-quiz-result " + (correct ? "is-right" : "is-wrong");
      result.innerHTML =
        `<strong>${correct ? "Right." : "Not quite."}</strong> ` + (q.why ? inline(q.why) : "");
    });
    return box;
  }

  function run() {
    document.querySelectorAll("code.language-quiz").forEach((code) => {
      const pre = code.closest("pre") || code;
      const questions = parse(code.textContent);
      if (!questions.length) return;
      const quiz = document.createElement("div");
      quiz.className = "psync-quiz-set";
      questions.forEach((q, i) => quiz.appendChild(render(q, i + 1)));
      // mdbook may wrap the block (buttons, a container); replace the outermost wrapper.
      const wrapper = pre.parentElement && pre.parentElement.classList.contains("code-wrapper")
        ? pre.parentElement
        : pre;
      wrapper.replaceWith(quiz);
    });
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", run);
  else run();
})();
