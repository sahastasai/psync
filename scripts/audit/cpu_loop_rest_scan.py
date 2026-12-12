#!/usr/bin/env python3
"""For loops in async fns: an awaited `let x = ...await` in the body, then a CPU-heavy statement
using x later in the same body (no await in it). Candidates for loop rests on threads."""
import re, sys, pathlib
CPU = re.compile(r"\b(from_slice|from_str|from_reader|from_value|parse|decode|decompress|deserialize|"
                 r"serialize|to_string_pretty|sort|sort_by|sort_unstable|hash|digest|sha256|blake3|"
                 r"encode|compress|render|tokenize|canonicalize|diff|zstd|gzip|base64)\b")
LET = re.compile(r"^let\s+(?:mut\s+)?([a-z_][a-z0-9_]*)\b[^=]*=\s*(.*\.await\??)\s*;$")
def block_after(text, i):
    depth, j = 1, i
    while j < len(text) and depth:
        depth += {'{': 1, '}': -1}.get(text[j], 0); j += 1
    return text[i:j-1]
def stmts(body):
    out, cur, d = [], [], 0
    for ch in body:
        cur.append(ch)
        if ch in "({[": d += 1
        elif ch in ")}]":
            d -= 1
            if d == 0 and ch == "}" and "".join(cur).strip().startswith(("if", "for", "while", "match", "loop")):
                out.append("".join(cur)); cur = []
        elif ch == ";" and d == 0:
            out.append("".join(cur)); cur = []
    if "".join(cur).strip(): out.append("".join(cur))
    return [" ".join(s.split()) for s in out if s.strip()]
for root in sys.argv[1:]:
    for path in pathlib.Path(root).rglob("*.rs"):
        if any(p in path.parts for p in ("target", "tests", "benches", "examples", "testing")) or path.name.endswith("tests.rs"): continue
        text = path.read_text(errors="ignore")
        for fm in re.finditer(r"\basync\s+fn\s+([a-zA-Z0-9_]+)[^{;]*\{", text):
            if re.search(r"#\[(tokio::)?test", text[max(0, fm.start()-200):fm.start()]): continue
            body = block_after(text, fm.end())
            for lm in re.finditer(r"\bfor\s+[^{]*?\bin\b[^{]*\{", body):
                lb = block_after(body, lm.end())
                ss = stmts(lb)
                for i, s in enumerate(ss):
                    m = LET.match(s)
                    if not m: continue
                    v = m.group(1)
                    for t in ss[i+1:]:
                        if ".await" not in t and re.search(r"\b"+re.escape(v)+r"\b", t) and CPU.search(t):
                            line = text.count("\n", 0, fm.end() + lm.start()) + 1
                            print(f"{path}:{line}\t{fm.group(1)}\t{v}->{CPU.search(t).group(1)}\t{t[:90]}")
                            break
                    else: continue
                    break
