#!/usr/bin/env python3
"""Find async fns with >=2 awaited bindings that each feed a CPU-heavy statement later in the
same block: candidates for #[psync::par] CPU tails. Heuristic, top-level statements only."""
import re, sys, pathlib

CPU = re.compile(r"\b(from_slice|from_str|from_reader|from_value|parse|decode|decompress|"
                 r"deserialize|serialize|to_string_pretty|to_vec_pretty|sort|sort_by|sort_unstable|"
                 r"hash|digest|sha256|blake3|encode|compress|render|tokenize|validate|verify|"
                 r"canonicalize|diff|merge|build_index|zstd|gzip|base64)\b")
AWAIT_LET = re.compile(r"^\s*let\s+(?:mut\s+)?([a-z_][a-z0-9_]*)\b[^=]*=\s*(.*\.await\??)\s*;?\s*$")

def fn_bodies(text):
    for m in re.finditer(r"\basync\s+fn\s+([a-zA-Z0-9_]+)[^{;]*\{", text):
        start = m.end()
        depth, i = 1, start
        while i < len(text) and depth:
            c = text[i]
            if c == "{": depth += 1
            elif c == "}": depth -= 1
            i += 1
        yield m.group(1), text.count("\n", 0, m.start()) + 1, text[start:i - 1]

def top_statements(body):
    """Split the body's top level into statements (by ; at depth 0, or a closing } at depth 0)."""
    out, cur, depth = [], [], 0
    for ch in body:
        cur.append(ch)
        if ch in "({[": depth += 1
        elif ch in ")}]":
            depth -= 1
            if depth == 0 and ch == "}" and "".join(cur).strip().startswith(("if", "for", "while", "match", "loop")):
                out.append("".join(cur)); cur = []
        elif ch == ";" and depth == 0:
            out.append("".join(cur)); cur = []
    if "".join(cur).strip(): out.append("".join(cur))
    return [" ".join(s.split()) for s in out if s.strip()]

hits = []
for root in sys.argv[1:]:
    for path in pathlib.Path(root).rglob("*.rs"):
        if any(p in path.parts for p in ("target", "tests", "benches", "examples")): continue
        try: text = path.read_text(errors="ignore")
        except Exception: continue
        for name, line, body in fn_bodies(text):
            stmts = top_statements(body)
            pairs = []
            for i, s in enumerate(stmts):
                m = AWAIT_LET.match(s) if s.startswith("let") else None
                if not m: continue
                var = m.group(1)
                for t in stmts[i + 1:]:
                    if ".await" in t: continue
                    if re.search(r"\b" + re.escape(var) + r"\b", t) and CPU.search(t):
                        pairs.append((var, CPU.search(t).group(1)))
                        break
            if len(pairs) >= 2:
                hits.append((str(path), line, name, pairs))
for p, l, n, pairs in hits:
    print(f"{p}:{l}\t{n}\t" + ", ".join(f"{v}->{c}" for v, c in pairs))
print(f"# {len(hits)} candidate functions", file=sys.stderr)
