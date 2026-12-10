#!/usr/bin/env python3
"""Write a crate holding graph_suite example functions with `async` erased, for Charon.

Charon does not translate coroutines, so an `async fn` cannot go through it as written. Awaits
only sequence the body: the erased function makes the same calls, on the same places, in the same
order. This script writes `async fn f(..)` as `pub fn f(..)` and drops every `.await`, keeping
each function on the lines it has in the example file, so the compiled statements' source lines
are the certificate's. The stand-ins the functions call (methods returning
`impl Future<Output = T>`) become declarations returning `T` in a crate of their own, `stubs`:
Charon translates no body of another crate, so each is body-less, and a spec says what it does
(`suite2lean.py`).

    erase.py OUT examples/graph_suite/sequential_awaits.rs disable   # writes OUT/src/lib.rs and
                                                                    # OUT/stubs/src/lib.rs

Two more forms of NAME, for files that are not graph_suite's shape (`tests/graph.rs`): `=Name`
keeps the struct, enum, `impl` block or constant `Name` as written, on its lines; `~name` makes the
free `async fn name` a stub, declared from its signature (`async fn io<T>(ticks: u32, value: T) ->
T` becomes `pub fn io<T>(ticks: u32, value: T) -> T`). A kept method keeps the lines of the `impl`
around it.
"""
import os
import re
import sys


def block_end(lines, start):
    """The index of the line closing the item that opens at `start` (indentation-based)."""
    indent = len(lines[start]) - len(lines[start].lstrip())
    for i in range(start + 1, len(lines)):
        if lines[i].strip() == "}" and len(lines[i]) - len(lines[i].lstrip()) == indent:
            return i
    sys.exit(f"no end for line {start + 1}")


def main():
    out_dir, path, *names = sys.argv[1:]
    src = open(path).read().split("\n")
    out = [""] * len(src)
    free_stubs = []
    for name in [n for n in names if n[0] in "=~"]:
        n = name[1:]
        if name[0] == "=":
            starts = [i for i, l in enumerate(src) if re.match(
                rf"(?:pub )?(?:struct|enum|const|static) {n}\b|impl {n} \{{", l)]
            if not starts:
                sys.exit(f"no item {n} in {path}")
            for start in starts:  # the type and its `impl` blocks
                end = start if src[start].rstrip().endswith(";") else block_end(src, start)
                # Derives (`#[derive(Debug)]`) are left out, their line empty: the kept functions do
                # not use them, and their bodies (`fmt`) are not what the certificates are about.
                for i in range(start, end + 1):
                    out[i] = src[i]
        else:
            start = next((i for i, l in enumerate(src) if re.match(rf"async fn {n}\b", l)), None)
            if start is None:
                sys.exit(f"no `async fn {n}` in {path}")
            sig = " ".join(src[start:block_end(src, start) + 1])
            sig = " ".join(sig[:sig.index("{")].split()).replace("async fn", "pub fn", 1)
            free_stubs.append(sig + " { loop {} }")
    names = [n for n in names if n[0] not in "=~"]
    for name in names:
        start = next((i for i, l in enumerate(src) if re.search(rf"\basync fn {name}\(", l)), None)
        if start is None:
            # A synchronous helper the functions call (`read_avro_schema`): kept as written, so
            # Charon translates its body.
            start = next((i for i, l in enumerate(src) if re.match(rf"pub fn {name}\(", l)), None)
        if start is None:
            sys.exit(f"no `async fn {name}` or `pub fn {name}` in {path}")
        if src[start].startswith(" "):
            # A method: the `impl` around it too, its first and last lines.
            outer = max(i for i in range(start) if re.match(r"impl \w+ \{", src[i]))
            out[outer], out[block_end(src, outer)] = src[outer], src[block_end(src, outer)]
        for i in range(start, block_end(src, start) + 1):
            out[i] = re.sub(r"^(\s*)(?:pub )?async fn", r"\1pub fn", src[i], count=1) if i == start else src[i]
            out[i] = out[i].replace(".await", "")
            if re.fullmatch(r"\s*#\[psync::\w+[^\]]*\]\s*", out[i]):
                out[i] = ""  # psync's hints guide only the macro; the line stays, empty
    # The macro's own attribute (`#[graph(..)]` on a kept `impl`'s method) guides only the macro.
    out = ["" if re.fullmatch(r"\s*#\[(?:psync::)?graph\b.*\]\s*", l) else l for l in out]
    # The stand-ins, as declarations after the functions: every unit struct; every `pub fn` of an
    # `impl` block, a method returning `impl Future<Output = T>` as returning `T`; and every free
    # `pub fn` returning `impl Future<Output = T>`, likewise.
    FUT = r"impl std::future::Future<Output = (.*?)>"
    stubs = []
    text = "\n".join(src)
    structs = re.findall(r"^pub struct (\w+);", text, re.M)
    stubs += [f"pub struct {ty};" for ty in structs]
    # Other type definitions (enums, structs with fields) as written, with the file's `use std`
    # imports they may need.
    stubs[:0] = [" ".join(u.split()) for u in re.findall(r"^use std::.*?;", text, re.S | re.M)]
    for m in re.finditer(r"^(?:#\[derive[^\n]*\n)?pub (?:enum|struct) (\w+)(?:\(.*?\);|\s*\{.*?^\})", text, re.S | re.M):
        structs.append(m.group(1))
        stubs.append(m.group(0))
    def decl(f, args, ret, indent=""):
        args = " ".join(args.split()).rstrip(",")
        return f"{indent}pub fn {f}({args}) -> {' '.join(ret.split())} {{ loop {{}} }}"
    for m in re.finditer(r"^impl (\w+) \{(.*?)^\}", text, re.S | re.M):
        ty, body = m.group(1), m.group(2)
        fns = [(f, a, r1 or r2) for f, a, r1, r2 in re.findall(
            rf"pub fn (\w+)\(([^)]*)\)\s*->\s*(?:{FUT}|([^{{]+?))\s*\{{", body, re.S)]
        if not fns:
            continue
        if ty not in structs:
            stubs.append(f"pub struct {ty};")
        stubs.append(f"impl {ty} {{")
        stubs += [decl(f, a, r, "    ") for f, a, r in fns]
        stubs.append("}")
    for f, args, ret in re.findall(rf"^pub fn (\w+)\(([^)]*)\)\s*->\s*{FUT}\s*\{{", text, re.S | re.M):
        if f not in names:
            stubs.append(decl(f, args, ret))
    stubs += free_stubs
    header = "// Generated by scripts/charon/erase.py from " + path.split("examples/")[-1] + ": do not edit.\n"
    os.makedirs(f"{out_dir}/src", exist_ok=True)
    os.makedirs(f"{out_dir}/stubs/src", exist_ok=True)
    with open(f"{out_dir}/src/lib.rs", "w") as f:
        # Line 1 and 2 are the header; the functions keep their lines from line 3 on.
        # The file's `use std` imports go on line 2 too, so the functions keep their lines.
        uses = " ".join(" ".join(u.split()) for u in re.findall(r"^use std::.*?;", text, re.S | re.M))
        f.write(header + "#![allow(unused, clippy::all)] use stubs::*; " + uses + "\n" + "\n".join(out[2:]))
    with open(f"{out_dir}/stubs/src/lib.rs", "w") as f:
        f.write(header + "\n".join(stubs) + "\n")

if __name__ == "__main__":
    main()
