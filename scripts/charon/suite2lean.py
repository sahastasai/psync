#!/usr/bin/env python3
"""Tie psync's certificates for graph_suite examples to their compiled code, with the library
calls they make modelled by resource specs.

    python3 erase.py ../../examples/graph_suite/sequential_awaits.rs disable > suite/src/lib.rs
    cd suite && charon cargo --preset=aeneas --opaque 'suite::{impl ...}' --start-from suite::disable
    suite2lean.py suite/suite.llbc index.json verify/Certs.lean suite/specs.txt c45 > verify/CharonSuite.lean

The examples are `async`, and Charon does not translate coroutines: `erase.py` writes each one
with `async` and `.await` removed, on its own source lines (the same calls, in the same order).
The stand-ins for the real libraries become body-less declarations, and a spec says what each
does, in psync's own spec form (`[spec]` in `psync.toml`):

    Client::get_account_data = read(target = 0)
    Client::set_account_data = write(target = 0)

The models (stated in the output, and so assumed):
- a service is a place of its own, `SVC.i`, one per receiver type; a call whose spec names a target
  argument touches the place of that argument's text under it, one character at a time and closed
  by an end mark (`SVC.i.c₀.c₁….END`), so two different keys never overlap (psync's own `t/…`
  encoding of targets); a spec without a target, or a target whose text is unknown, touches the
  whole service;
- `read` assigns the call's result from that place; `write` assigns that place from the call's
  other reference arguments;
- `format!("lit{..}")` makes a string whose text starts with `lit`, so a target made by it is the
  open place of `lit`, with no end mark (it overlaps every key starting with `lit`), and reads
  the formatted values;
- a node's return (`return Err(..)` from `?`, or the function's result) writes its own exit slot,
  `0.k` for node `k`, not the return place `0`: psync's generated code records each node's exit
  and the first one in program order is the function's (proved in `verify/Exits.lean`, and checked
  against runs by `scripts/plan-run.sh`);
- `Deref` on a `String` is the identity on the reference; `Try::branch` and `from_residual` move
  values (as in `fixture2lean.py`); drops do nothing.
Anything else stops the script.

Lean then decides `hindB` for the certificate as `psync-cert` wrote it against the compiled
statements of its nodes, and the link check, without trusting this script.
"""
import json
import os
import re
import sys

import fixture2lean as F
import llbc2lean as L

SVC = 996
# Past every character: closes a target whose whole text is known.
END = 0x110000


def parse_specs(path):
    """`Type::method = read|write[(target = N)]|pure` per line: {method: (type, kind, target)}.
    `pure`: a function of its receiver and arguments, touching nothing else (no service). A free
    function is named alone (`io = read`): type `None`, its own service, and no receiver."""
    out = {}
    for line in open(path):
        line = line.split("#")[0].strip()
        if not line:
            continue
        m = re.fullmatch(r"(?:(\w+)::)?(\w+)\s*=\s*(read|write|pure)(?:\(\s*target\s*=\s*(\d+)\s*\))?", line)
        if not m:
            sys.exit(f"bad spec: {line}")
        ty, method, kind, target = m.groups()
        out[method] = (ty, kind, None if target is None else int(target))
    return out


# Library functions with no effect, by the last segments of their path: `Vec::len`, `Result`/`Option`
# adapters, and `==`/`!=` on references. (Indexing an array is modelled apart: it returns a reference.) Each reads its arguments into its result.
PURE_LIBRARY = {
    ("vec", "len"),
    ("result", "ok"),
    ("option", "flatten"),
    ("option", "unwrap_or"),
    ("cmp", "impls", "eq"),
    ("cmp", "impls", "ne"),
    # Iterating: `into_iter` makes an iterator from the collection it reads.
    ("vec", "into_iter"),
    ("slice", "iter"),
    # Making values: `to_string` copies what it reads; `Vec::with_capacity` makes an empty vector.
    ("string", "to_string"),
    ("vec", "with_capacity"),
    ("set", "new"),
    ("set", "len"),
    ("clone", "clone"),
    ("string", "clone"),
    ("Iterator", "collect"),
    ('vec', 'new'),
    ('Iterator', 'filter'),
    ('string', 'from'),
    ("map", "len"),
    ("cmp", "impls", "max"),
    ("map", "new"),
    ("map", "contains_key"),
    ("map", "into_iter"),
    ("array", "iter", "into_iter"),
}

# Library functions that update the collection their first argument refers to.
WRITE_LIBRARY = {
    ("vec", "push"),
    ("set", "insert"),
    ("map", "remove"),
    ("map", "insert"),
    ("map", "clear"),
    ("vec", "clear"),
}

# Library functions returning a reference into their first argument (a part of it): the result
# names the argument's place, as indexing does.
REF_LIBRARY = {
    ("str", "trim_start_matches"),
    ("vec", "deref"),
}


class Fn(F.Fn):
    def __init__(self, decl, ids, ctx):
        super().__init__(decl, ids, ctx)
        self.next_dests, self.items = set(), set()
        self.keying = False  # a loop's template body: keys that are the item use the key mark
        self.collections = {}  # iterator local -> the collection's place
        self.iterated = {}  # `next`'s destination -> the iterator's place
        self.item_coll = {}  # `next`'s destination -> the collection's place
        self.item_of = {}  # item local -> `next`'s destination
        self.texts = {}  # place -> ("lit" | "prefix", text)
        self.field_refs = {}  # (local, field) -> the place a reference stored there points to

    def text_of(self, place):
        place = (place[0], list(place[1]))
        if place[0] == F.STR:
            for s, k in self.ctx["strings"].items():
                if [k] == place[1]:
                    return ("lit", s)
        return self.texts.get((place[0], tuple(place[1])))

    def service(self, ty):
        return self.ctx["services"].setdefault(ty, len(self.ctx["services"]))

    def statement(self, kind):
        """As `_statement`; a move or copy of a value whose text is known carries the text."""
        st = self._statement(kind)
        if st and st[0] == "assign" and st[2] == "(fun a _ => a)" and st[3][0] == "place":
            text = self.text_of(st[3][1])
            if text is not None:
                self.texts[(st[1][0], tuple(st[1][1]))] = text
        return st

    def _statement(self, kind):
        if isinstance(kind, dict) and "Call" in kind:
            call = kind["Call"]
            func = call["call"]["func"]["Regular"]["kind"]
            args = call["call"]["args"]
            dest = call["dest"]
            if "Trait" in func:
                trait = self.ctx["trait_name"](func["Trait"][0])
                if trait == "Deref" and len(args) == 1:
                    self.refs[dest["kind"]["Local"]] = self.ref_operand(args[0])
                    return None
            else:
                target = self.ids["by_id"][func["Fun"]]
                path = [list(x.values())[0][0] for x in target["item_meta"]["name"] if "Ident" in x]
                name = path[-1]
                spec = self.ctx["specs"].get(name)
                if path[0] == "stubs" and spec:
                    return self.spec_call(spec, args, dest, name)
                if path[-2:] == ["string", "deref"] and len(args) == 1:
                    # `<String as Deref>::deref`, resolved: the identity on the reference.
                    self.refs[dest["kind"]["Local"]] = self.ref_operand(args[0])
                    return None
                if tuple(path[-2:]) in WRITE_LIBRARY and args and self.is_ref_operand(args[0]):
                    # A collection's update (`push`, `insert`, `remove`, `clear`): writes the
                    # collection, from itself and the other arguments (a reference argument by the
                    # place it names), and its result is read from the collection.
                    v = self.ref_operand(args[0])
                    st = None
                    for a in args[1:] or [None]:
                        x = ("const", 0) if a is None else (
                            ("place", self.ref_operand(a)) if self.is_ref_operand(a) else self.operand(a))
                        u = ("assign", v, "(fun a b => a + b)", ("place", v), x)
                        st = u if st is None else ("seq", st, u)
                    return ("seq", st,
                            ("assign", self.place(dest), "(fun a _ => a)", ("place", v), ("const", 0)))
                if tuple(path[-2:]) in REF_LIBRARY and args and self.is_ref_operand(args[0]):
                    self.refs[dest["kind"]["Local"]] = self.ref_operand(args[0])
                    return None
                if path[-2:] == ["array", "index"] and len(args) == 2 and self.is_ref_operand(args[0]):
                    # `<[T; N] as Index>::index`: a reference into the array, taken as naming the
                    # whole array (any element), like `Deref`.
                    self.refs[dest["kind"]["Local"]] = self.ref_operand(args[0])
                    return None
                if name == "next" and any("iter" in seg for seg in path) and len(args) == 1 \
                        and self.is_ref_operand(args[0]):
                    # `Iterator::next(&mut it)`: advances the iterator (reads and writes it) and
                    # reads it into the next item.
                    it = self.ref_operand(args[0])
                    self.next_dests.add(dest["kind"]["Local"])
                    self.iterated[dest["kind"]["Local"]] = it
                    # The collection is the one the latest `into_iter` read, before this loop.
                    if self.collections:
                        self.item_coll[dest["kind"]["Local"]] = list(self.collections.values())[-1]
                    return ("seq",
                            ("assign", self.place(dest), "(fun a _ => a)", ("place", it), ("const", 0)),
                            ("assign", it, "(fun a _ => a + 1)", ("place", it), ("const", 0)))
                if (tuple(path[-2:]) in (("vec", "into_iter"), ("slice", "iter"))
                        or tuple(path[-3:]) == ("array", "iter", "into_iter")) and len(args) == 1:
                    # The collection a `for` loop iterates over: what the iterator reads (by
                    # reference, or the vector itself, moved in).
                    o = args[0]
                    self.collections[dest["kind"]["Local"]] = (
                        self.ref_operand(o) if self.is_ref_operand(o) else self.operand(o)[1])
                if any(tuple(path[-len(k):]) == k for k in PURE_LIBRARY):
                    # A library function with no effect: its result is computed from its arguments
                    # (a reference argument by the place it names), and it touches nothing else.
                    if len(args) > 2:
                        raise L.Unsupported(f"{'::'.join(path)} with {len(args)} arguments")
                    ops = [("place", self.ref_operand(a)) if self.is_ref_operand(a) else self.operand(a)
                           for a in args] + [("const", 0), ("const", 0)]
                    return ("assign", self.place(dest), "(fun a b => a + b)", ops[0], ops[1])
                if path[:2] == ["core", "hint"] and name == "must_use":
                    # The identity.
                    return ("assign", self.place(dest), "(fun a _ => a)", self.operand(args[0]), ("const", 0))
                constructor = path[:2] == ["core", "fmt"] and (name == "new" or name.startswith("new_"))
                if path[-2:] == ["fmt", "format"] or constructor:
                    # Formatting reads its arguments into the result.
                    ops = [("place", self.ref_operand(a)) if self.is_ref_operand(a) else self.operand(a)
                           for a in args] + [("const", 0), ("const", 0)]
                    d = self.place(dest)
                    if path[-1] == "format":
                        prefix = self.ctx["format_prefix"].get(dest["kind"]["Local"])
                        if prefix is None:
                            raise L.Unsupported("format! whose literal prefix is not known")
                        self.texts[(d[0], tuple(d[1]))] = ("prefix", prefix)
                    return ("assign", d, "(fun a b => a + b)", ops[0], ops[1])
        if isinstance(kind, dict) and "Assign" in kind:
            dst, rv = kind["Assign"]
            if ("Use" in rv and "Local" in dst["kind"]
                    and "Projection" in json.dumps(rv["Use"][0])[:40]):
                # The item of a `for` loop: the reference in `Some(x)` of what `next` returned. It
                # names the item itself, a place of its own, `x` (`LoopFootprint.lean` reads it
                # as element i of the collection in item i's copy).
                o = rv["Use"][0]
                (_, pl), = [(k, v) for k, v in o.items() if k in ("Copy", "Move")]
                pl = pl[0] if isinstance(pl, list) else pl
                pk = pl["kind"]
                if ("Projection" in pk and "Local" in pk["Projection"][0]["kind"]
                        and pk["Projection"][0]["kind"]["Local"] in self.next_dests):
                    d = dst["kind"]["Local"]
                    self.refs[d] = (d, [])
                    self.items.add(d)
                    self.item_of[d] = pk["Projection"][0]["kind"]["Local"]
                    return None
            if ("Use" in rv and "Local" in dst["kind"] and self.is_ref(dst["kind"]["Local"])
                    and "Read" in rv["Use"][0] and "Global" in rv["Use"][0]["Read"]["kind"]):
                # A reference to a string constant (`unwrap_or("all")`): it names the string's place.
                gid = rv["Use"][0]["Read"]["kind"]["Global"]["id"]
                self.refs[dst["kind"]["Local"]] = self.str_place(self.global_text(gid))
                return None
            if "Aggregate" in rv and "Local" in dst["kind"]:
                # A struct or enum built from operands (`fmt::Arguments`, `Ok(8)`): reads them all,
                # and a reference stored in a field still names its place.
                fields = rv["Aggregate"][1]
                for i, o in enumerate(fields):
                    if "Const" not in o and self.is_ref_operand(o):
                        self.field_refs[(dst["kind"]["Local"], i)] = self.ref_operand(o)
                ops = [("place", self.ref_operand(o)) if "Const" not in o and self.is_ref_operand(o)
                       else self.operand(o) for o in fields] + [("const", 0), ("const", 0)]
                return ("assign", self.place(dst), "(fun a b => a + b)", ops[0], ops[1])
            if "Ref" in rv and "Local" in dst["kind"] and "Global" not in rv["Ref"]["place"]["kind"]:
                # `&x` or `&*r`: the reference names the place.
                try:
                    self.refs[dst["kind"]["Local"]] = self.ref_place(rv["Ref"]["place"])
                    return None
                except L.Unsupported:
                    pass
        return super().statement(kind)

    def place(self, p):
        """As `llbc2lean`, also through a reference stored in a field of a local (`*(a.0)`)."""
        k = p["kind"]
        if "Projection" in k and k["Projection"][1] == "Deref":
            base = k["Projection"][0]["kind"]
            if "Projection" in base and isinstance(base["Projection"][1], dict) \
                    and "Field" in base["Projection"][1] and "Local" in base["Projection"][0]["kind"]:
                key = (base["Projection"][0]["kind"]["Local"], base["Projection"][1]["Field"][1])
                if key in self.field_refs:
                    return self.field_refs[key]
        return super().place(p)

    def arms(self, sw):
        return [self.block_stmts(b) for b in sw["branches"]]

    def node(self, stmts, lines, line_of, pick=None):
        """The compiled statements of the certificate node on source lines `lines`.

        Charon nests the rest of a block inside the arm of each `?` that continues, and gives the
        `match` itself no line. So a node is cut by structure: its statements are those on its
        lines, at any depth, in order; a `match` right after one of them is the node's own (its
        exit test, `?`), and keeps of each arm what is on the node's lines; any other `match` is
        passed through. A continuation Charon copied into both arms compiles the same in each and
        is kept once; if the arms differ and both hold some of the node, it is an `ite` on the
        scrutinee."""
        inside = pick or (lambda s: lines[0] <= line_of(s) <= lines[1])

        def collect(ss):
            out, prev_inside = [], False
            for s in ss:
                kind = s["kind"]
                if kind == "Return" or isinstance(kind, dict) and ("Break" in kind or "Continue" in kind):
                    # Leaving the branch: by `return`, or by `break`/`continue` (in a loop in a
                    # loop, Charon reaches a `?`'s return by breaking out of both).
                    break
                if isinstance(kind, dict) and "Switch" in kind:
                    sw = kind["Switch"]
                    parts = [collect(a) for a in self.arms(sw)]
                    if len(parts) != 2:
                        raise L.Unsupported(f"match with {len(parts)} arms")
                    if not prev_inside and parts[0] == parts[1]:
                        # A continuation Charon copied into both arms: the node does not depend
                        # on this `match`.
                        out += parts[0]
                    elif prev_inside or all(p != [] for p in parts):
                        out.append(("ite", self.scrutinee(sw), L.seq(parts[0]), L.seq(parts[1])))
                    else:
                        out += parts[0] + parts[1]
                    prev_inside = False
                    continue
                prev_inside = inside(s)
                if prev_inside:
                    st = self.statement(kind)
                    if st is not None:
                        out.append(st)
            return out

        def exit_slot(x):
            """The return place `0.…` as node `k`'s exit slot `0.k.…`."""
            if isinstance(x, tuple) and len(x) == 2 and x[0] == 0 and isinstance(x[1], list):
                return (0, [self.node_index] + x[1])
            if isinstance(x, tuple):
                return tuple(exit_slot(y) for y in x)
            return x

        return exit_slot(L.seq(collect(stmts)))

    def setup(self, ss):
        """Run every statement's bookkeeping (references, texts) in program order, at any depth."""
        for s in ss:
            kind = s["kind"]
            if isinstance(kind, dict) and "Switch" in kind:
                for a in self.arms(kind["Switch"]):
                    self.setup(a)
                continue
            if isinstance(kind, dict) and "Loop" in kind:
                self.setup(self.block_stmts(kind["Loop"]))
                continue
            try:
                self.statement(kind) if kind != "Return" else None
            except L.Unsupported:
                pass

    def global_text(self, gid):
        """The text of a string constant global, through a global that is a reference to one."""
        try:
            return self.literal(gid)
        except L.Unsupported:
            # A promoted constant (`&"mute"` in `x != "mute"`) is initialised by a function;
            # Charon records the literal it was promoted from.
            g = self.ctx["globals"][gid]
            name = g["item_meta"]["name"][-1]
            text = g["item_meta"].get("source_text", "")
            if "Builtin" in name and name["Builtin"][0] == "PromotedConst" and re.fullmatch(r'"[^"\\]*"', text):
                return text[1:-1]
            raise L.Unsupported(f"global {gid} is not a string constant")

    def is_ref_operand(self, o):
        if not any(k in o for k in ("Copy", "Move")):
            return False  # a constant
        (_, p), = [(k, v) for k, v in o.items() if k in ("Copy", "Move")]
        p = p[0] if isinstance(p, list) else p
        return "Local" in p["kind"] and self.is_ref_local(p["kind"]["Local"])

    def ref_place(self, p):
        """The place `&p` points to: a local, a field of one, or what a reference points to."""
        k = p["kind"]
        if "Local" in k:
            return (k["Local"], [])
        if "Projection" in k:
            inner, proj = k["Projection"]
            if proj == "Deref" and "Local" in inner["kind"] and self.is_ref_local(inner["kind"]["Local"]):
                return self.target(inner["kind"]["Local"])
            if isinstance(proj, dict) and "Field" in proj:
                base = self.ref_place(inner)
                return (base[0], base[1] + [proj["Field"][1]])
        raise L.Unsupported(f"reference to {json.dumps(p)[:80]}")

    def reads_into(self, dest, ops):
        """`dest` computed from every operand in `ops`: what a call reads into its result."""
        ops = list(ops) + [("const", 0)] * max(0, 2 - len(ops))
        d = self.place(dest)
        st = ("assign", d, "(fun a b => a + b)", ops[0], ops[1])
        for o in ops[2:]:
            st = ("seq", st, ("assign", d, "(fun a b => a + b)", ("place", d), o))
        return st

    def arg_ops(self, args):
        """Each argument as data: a reference by the place it names."""
        # A constant (`io(T, ..)`, `T` a `const`) reads no place.
        return [("const", 0) if not any(k in a for k in ("Copy", "Move")) else
                ("place", self.ref_operand(a)) if self.is_ref_operand(a) else self.operand(a)
                for a in args]

    def spec_call(self, spec, args, dest, name):
        ty, kind, target = spec
        if kind == "pure":
            # Reads every argument, the receiver included, into the result.
            return self.reads_into(dest, self.arg_ops(args))
        svc = self.service(ty if ty is not None else name)
        place = (SVC, [svc])
        rest = args[1:] if ty is not None else args  # after the receiver, if any
        if target is not None:
            tp = self.ref_operand(rest[target])
            text = self.text_of(tp)
            if self.keying and tp[0] in self.items and not tp[1]:
                # The key is the loop's item: in the loop's template body, the key mark, which
                # item i's copy reads as its own key (`LoopFootprint.lean`, `segK`). Elsewhere
                # (the function's summary), the whole service.
                place = (SVC, [svc, KEY])
            elif text is not None:
                # A whole text ends with END, so two different texts never overlap; a `format!`
                # prefix stays open and overlaps every text that starts with it.
                place = (SVC, [svc] + [ord(c) for c in text[1]] + ([END] if text[0] == "lit" else []))
        if kind == "read":
            # The result is read from the service and from every other argument (`io(T, value)`
            # returns `value`; an argument that is carried state is read, not just the service).
            return self.reads_into(dest, [("place", place)] +
                                   self.arg_ops([a for i, a in enumerate(rest) if i != target]))
        data = self.arg_ops([a for i, a in enumerate(rest) if i != target])
        data += [("const", 0), ("const", 0)]
        return ("assign", place, "(fun a b => a + b)", data[0], data[1])


def main():
    llbc, index_path, certs_path, specs_path, *ids_wanted = sys.argv[1:]
    certs_text = open(certs_path).read()
    raw, ctx, ids, local, line_of = F.load(llbc)
    ctx["crate"] = raw["crate_name"]
    ctx["specs"] = parse_specs(specs_path)
    CTX.update(ids=ids, specs=ctx["specs"])
    ctx["services"] = {}
    # `format!` calls: the literal before the first `{`, from their source line on.
    ctx["format_prefix"] = {}

    def scan(x):
        if isinstance(x, dict):
            k = x.get("kind")
            if isinstance(k, dict) and "Call" in k:
                func = k["Call"]["call"]["func"]["Regular"]["kind"]
                if "Fun" in func:
                    t = ids["by_id"][func["Fun"]]
                    path = [list(y.values())[0][0] for y in t["item_meta"]["name"] if "Ident" in y]
                    if path[-2:] == ["fmt", "format"]:
                        line = line_of(x)
                        # The call may span lines: its literal can follow `format!(` on the next.
                        text = "\n".join(SOURCE[line - 1 : line + 2])
                        m = re.search(r'format!\(\s*"([^"{]*)', text)
                        if not m:
                            raise L.Unsupported(f"no format! literal on line {line}")
                        ctx["format_prefix"][k["Call"]["dest"]["kind"]["Local"]] = m.group(1)
            for y in x.values():
                scan(y)
        elif isinstance(x, list):
            for y in x:
                scan(y)

    lib = [f for f in raw["files"] if f.get("crate_name") == raw["crate_name"] and f.get("name") == {"Local": "src/lib.rs"}]
    if len(lib) != 1 or not lib[0].get("contents"):
        sys.exit("the LLBC records no single src/lib.rs with its contents")
    SOURCE.extend(lib[0]["contents"].split("\n"))
    scan(local)
    fns = [Fn(f, ids, ctx) for f in local]
    bodies, skipped = [], []
    for k, fn in enumerate(fns):
        try:
            body, _ = fn.translate(fn.block_stmts(fn.block))
        except L.Unsupported as e:
            if L.name_of(fn.decl) in ("call", "call_mut", "call_once"):
                # A closure passed to an iterator adapter (`filter(|m| ..)`), which the model of
                # the adapter does not run: left out, provided no translated body calls it.
                skipped.append((k, f"{e}"))
                body = ("nop",)
            else:
                sys.exit(f"{L.name_of(fn.decl)}: unsupported: {e}")
        bodies.append(body)

    def calls(x):
        if isinstance(x, tuple) and x and x[0] == "call":
            yield x[1]
        if isinstance(x, tuple):
            for y in x[1:]:
                yield from calls(y)
    called = {f for b in bodies for f in calls(b)}
    if any(k in called for k, _ in skipped):
        sys.exit("a closure left out of the model is called by a translated body")
    ctx["skipped"] = [k for k, _ in skipped]
    S = L.summaries(bodies)
    names = [L.name_of(f) for f in local]
    index = {c["id"]: c for c in json.load(open(index_path))}
    specs = "; ".join(f"`{'' if t is None else t + '::'}{m} = {k}{'' if a is None else f'(target = {a})'}`"
                      for m, (t, k, a) in ctx["specs"].items())
    services = ", ".join(f"{i} = `{t}`" for t, i in ctx["services"].items())
    ns = os.environ.get("SUITE_NAMESPACE", "Suite")
    print(f"""import Certs
import Footprint
import LoopFootprint

/-!
# graph_suite certificates, against compiled code, with library specs

Generated by `scripts/charon/suite2lean.py` from Charon's LLBC of the examples with `async`
erased (`scripts/charon/erase.py`: the same calls in the same order, on the same source lines).
Do not edit. Functions: {', '.join(f'{i} = `{n}`' for i, n in enumerate(names))}.{"" if not ctx["skipped"] else chr(10) + chr(10) + "Closures left out (`.nop`), which no translated body calls: the iterator adapters they are passed to are modelled as functions of their arguments, so a closure's own effects are not in the model: " + ", ".join(f"{k}" for k in ctx["skipped"]) + "."}

Models of what has no body (the script's, and so assumed). The library calls, by their specs:
{specs}. A service is a place of its own, `{SVC}.i` ({services}); a target
argument's text extends it one character at a time, closed by the end mark {END} when the whole
text is known, so two different texts never overlap; `format!("lit{{..}}")` makes a text starting
with `lit`, an open place that overlaps every text starting with `lit`. A string constant is a place
of its own (`{F.STR}.k`: {', '.join(f'{k} = {s!r}' for s, k in ctx['strings'].items()) or 'none'}).
A node's return writes its own exit slot `0.k`, as psync's exits do (`Exits.lean`): the first in
program order is the function's. `Deref` is the identity on the reference, and `hint::must_use` on its value; the library functions in `PURE_LIBRARY` (`Vec::len`, `ok`, `flatten`, `unwrap_or`, `==`, `!=`, `into_iter`, `to_string`, `Vec::with_capacity`) read their arguments into their result and touch nothing else; indexing an array and `trim_start_matches` are a reference to their argument; `Vec::push` writes its vector; `Iterator::next` reads and writes its iterator; `Try::branch` and `from_residual` move values; drops do
nothing.

For each certificate, `hindB` is decided against the compiled statements of its nodes (by source
line): every pair of nodes that the certificate, as `psync-cert` wrote it, calls independent has
disjoint real footprints. With the link check and `check`, `cert_schedule_sound` gives the
theorem for the compiled code.
-/

namespace PsyncCharon.{ns}

open PsyncFootprint PsyncCert PsyncWorld PsyncCerts
""")
    for i, (n, b) in enumerate(zip(names, bodies)):
        print(f"/-- The body of `{n}`, from LLBC. -/\ndef body{i} : Stmt :=\n  {L.lstmt(b)}\n")
        print(f"/-- The summary of `{n}`. -/\ndef sum{i} : Fp := {L.lfp(S[i])}\n")
    print("def prog : Program := ⟨[" + ", ".join(f"(body{i}, sum{i})" for i in range(len(bodies))) + "]⟩\n")
    print("/-- $$\\mathrm{validB}(\\mathrm{prog}) = \\mathsf{true}$$\n\n**The link check passes** on the compiled examples. -/\ntheorem prog_valid : prog.validB = true := by decide\n")
    loops = [cid for cid in ids_wanted if "loop" in index[cid]]
    ids_wanted = [cid for cid in ids_wanted if cid not in loops]
    if loops:
        print(f"""/-- $$\\mathrm{{noKeyB}}_{{{KEY}}}(\\mathrm{{prog}}) = \\mathsf{{true}}$$

No summary uses the key mark `{KEY}`, so a loop's keys are only its items' (`Program.noKey`). -/
theorem prog_noKey : prog.noKeyB {KEY} = true := by decide
""")
    for cid in loops:
        emit_loop(cid, index[cid], names, fns, line_of, certs_text)
    for cid in ids_wanted:
        c = index[cid]
        k = names.index(c["function"])
        fn = fns[k]
        fn.refs, fn.texts, fn.field_refs, fn.sites = {}, {}, {}, 100
        stmts = fn.block_stmts(fn.block)
        # References and texts set up outside the nodes too (argument constants).
        fn.setup(stmts)
        nodes = []
        for k, lines in enumerate(c["lines"]):
            fn.node_index = k
            nodes.append(fn.node(stmts, lines, line_of))
        print(f"/-- The compiled statements of `{c['function']}`'s certificate nodes (lines {c['lines']}). -/")
        print(f"def st_{cid} : List Stmt := [\n  " + ",\n  ".join(L.lstmt(s, '  ') for s in nodes) + "]\n")
        # The certificate `check` accepts: as built, or without the observed state (the
        # examples' timers and logs, which the specs leave out of the compiled model).
        if f"theorem {cid}_ok : check {cid} = true" in certs_text:
            cert, tex, note = cid, cid, ""
        elif f"theorem {cid}_ok : check ({cid}.hiding {cid}_observed) = true" in certs_text:
            cert, tex = f"({cid}.hiding {cid}_observed)", f"{cid}.hiding"
            note = (f"\n\n`{cid}` is certified safe but for observed state: `check` accepts it without the\n"
                    f"places `{cid}_observed`, which the compiled model, under the specs, does not have.")
        else:
            sys.exit(f"{cid}: Certs.lean proves no `check` for it")
        tex = tex.replace("_", "\\_")
        print(f"""/-- $$\\mathrm{{hindB}}(\\mathtt{{{tex}}}, \\mathrm{{st}}) = \\mathsf{{true}}$$

Every pair of nodes that `{cid}` calls independent has disjoint footprints in the compiled code,
under the specs above.{note} -/
theorem {cid}_hindB : hindB prog.sum {cert} st_{cid} = true := by decide

/-- $$\\mathrm{{run}}(\\mathrm{{schedule}}) = \\mathrm{{run}}(\\mathrm{{st}}_0; \\dots)$$

**psync's schedule for `{c['function']}`, as compiled with `async` erased, equals its statements in
order**, for every fuel and every memory, under the specs above: the link check, `{cid}_hindB`
and `{cid}_ok` (`check`, in `Certs.lean`). -/
theorem {cid}_sound (n : Nat) {{ms : List (List Stmt)}}
    (hx : Execs ({cert}.levels.map (List.map (List.map (stmtAt st_{cid})))) ms) (m : Mem) :
    (memSys (prog.valid prog_valid) n).runAll ms.flatten m =
      (memSys (prog.valid prog_valid) n).runAll ((List.range {cert}.nodes.length).map (stmtAt st_{cid})) m :=
  cert_schedule_sound (prog.valid prog_valid) n {cert} st_{cid} {cid}_hindB {cid}_ok hx m
""")
    print(f"end PsyncCharon.{ns}")


# The exit slot of a loop item: a local of its own, outside the compiled function's numbering, so
# each item's exit is its own (the generated code records it per item).
EXIT = 9999
# psync's vector of a split loop's carried bindings, which the prefetched loop runs over: no local
# of the compiled function, so a place of its own.
COLLECTED = 99998
# psync's vector of a flattened loop's pairs.
PAIRS = 99997

# The key mark: in a loop's template body, the segment standing for the item's key.
KEY = 99999


def find_loops(stmts):
    for st in stmts:
        k = st["kind"]
        if isinstance(k, dict) and "Loop" in k:
            yield st
            yield from find_loops(k["Loop"]["statements"])
        if isinstance(k, dict):
            for v in k.values():
                if isinstance(v, dict) and "branches" in v:
                    for b in v["branches"]:
                        yield from find_loops(b["statements"])


def spec_call_in(x):
    """Some call in `x`, at any depth, is of a library function with a spec (an await)."""
    if isinstance(x, dict):
        k = x.get("kind")
        if isinstance(k, dict) and "Call" in k:
            func = k["Call"]["call"]["func"]["Regular"]["kind"]
            if "Fun" in func:
                t = CTX["ids"]["by_id"][func["Fun"]]
                name = [list(y.values())[0][0] for y in t["item_meta"]["name"] if "Ident" in y][-1]
                if name in CTX["specs"] and CTX["specs"][name][1] != "pure" \
                        and "Structured" not in (t.get("body") or {}):
                    return True
        return any(spec_call_in(y) for y in x.values())
    if isinstance(x, list):
        return any(spec_call_in(y) for y in x)
    return False


CTX = {}


def storage_live(stmts, nested=True):
    """The locals made live in these statements, at any depth: the ones scoped to them. With
    `nested=False`, not inside a nested loop."""
    out = set()
    def walk(x):
        if isinstance(x, dict):
            k = x.get("kind")
            if not nested and isinstance(k, dict) and "Loop" in k:
                return
            if isinstance(k, dict) and "StorageLive" in k:
                out.add(k["StorageLive"])
            for y in x.values():
                walk(y)
        elif isinstance(x, list):
            for y in x:
                walk(y)
    walk(stmts)
    return out


def mentions(x, skip=None):
    """The locals named in places in `x`, outside the statement `skip` and storage markers."""
    out = set()
    def walk(y):
        if y is skip:
            return
        if isinstance(y, dict):
            k = y.get("kind")
            if isinstance(k, dict) and ("StorageLive" in k or "StorageDead" in k):
                return
            if isinstance(k, dict) and "Local" in k and isinstance(k["Local"], int):
                out.add(k["Local"])
            for v in y.values():
                walk(v)
        elif isinstance(y, list):
            for v in y:
                walk(v)
    walk(x)
    return out


def walk_stmts(ss):
    """Every statement in `ss`, at any depth."""
    for st in ss:
        yield st
        k = st.get("kind")
        if isinstance(k, dict):
            for v in k.values():
                for y in (v if isinstance(v, list) else [v]):
                    if isinstance(y, dict):
                        for z in y.values():
                            if isinstance(z, list) and z and isinstance(z[0], dict) and "kind" in z[0]:
                                yield from walk_stmts(z)


def any_effect(x):
    """Whether a translated statement does anything (is not all `.nop`)."""
    return isinstance(x, tuple) and bool(x) and x[0] != "nop" and (
        x[0] != "seq" or any_effect(x[1]) or any_effect(x[2]))


def whole_writes(x):
    """The locals a translated statement assigns whole (`_k := ..`)."""
    if not isinstance(x, tuple) or not x:
        return set()
    if x[0] == "assign":
        return {x[1][0]} if not x[1][1] else set()
    return set().union(*(whole_writes(y) for y in x[1:] if isinstance(y, tuple)))


def reads_of(x):
    """The locals a translated statement reads, by their root."""
    if not isinstance(x, tuple) or not x:
        return set()
    if x[0] == "place":
        return {x[1][0]}
    if x[0] == "ite":
        return {x[1][0]} | reads_of(x[2]) | reads_of(x[3])
    if x[0] == "call":
        return {q[0] for j, q in x[2].items() if j != 0}
    return set().union(*(reads_of(y) for y in x[1:] if isinstance(y, tuple)))


def any_call(x):
    return isinstance(x, tuple) and bool(x) and (x[0] == "call" or any(any_call(y) for y in x[1:]))


def fresh_locals(stmts, loop, fn, whole):
    """Locals that are each item's own though not made live in the body (Charon may put a
    temporary's `StorageLive` before the loop): named nowhere in the function outside the loop,
    and in the compiled body (`whole`: the carried part, prefix and rest, in program order), read
    only after being wholly written. No value
    then flows from one iteration to another or out of the loop. A local this misses stays
    shared, which can only make a proof fail."""
    arity = fn.decl["body"]["Structured"]["locals"]["arg_count"]
    outside = mentions(stmts, skip=loop) | set(range(arity + 1))  # the return slot, parameters
    cand = mentions(fn.block_stmts(loop["kind"]["Loop"])) - outside
    bad = set()

    def root(p):
        return p[0]

    def read(o, d):
        if o[0] == "place" and root(o[1]) in cand and root(o[1]) not in d:
            bad.add(root(o[1]))

    def go(x, d):
        tag = x[0]
        if tag == "nop":
            return d
        if tag == "assign":
            _, dst, _, o1, o2 = x
            read(o1, d); read(o2, d)
            return d | {dst[0]} if not dst[1] else d
        if tag == "seq":
            return go(x[2], go(x[1], d))
        if tag == "ite":
            read(("place", x[1]), d)
            return go(x[2], d) & go(x[3], d)
        if tag == "while":
            read(("place", x[1]), d)
            go(x[2], d)
            return d
        if tag == "call":
            sigma = x[2]
            for j, q in sigma.items():
                if j != 0:
                    read(("place", q), d)
            q = sigma.get(0)
            return d | {q[0]} if q is not None and not q[1] else d
        raise L.Unsupported(f"statement {tag} in a loop body")

    go(whole, set())
    return cand - bad


def emit_loop(cid, c, names, fns, line_of, certs_text):
    """A loop certificate: the compiled body's prefix and rest (by source line), the item, the
    collection and the locals bound in the body, and `loopHindB` decided on them."""
    fn = fns[names.index(c["function"])]
    fn.refs, fn.texts, fn.field_refs, fn.sites = {}, {}, {}, 100
    fn.next_dests, fn.items, fn.collections, fn.iterated = set(), set(), {}, {}
    fn.item_coll, fn.item_of = {}, {}
    stmts = fn.block_stmts(fn.block)
    fn.setup(stmts)
    fn.keying = True
    (lo, hi) = c["loop"]
    # Charon gives a loop statement no line: a loop is dated by its first statement with one (the
    # `next()` of its `for`, on the `for` line), which is the certificate's first line.
    def loop_line(st):
        return next((line_of(x) for x in st["kind"]["Loop"]["statements"] if line_of(x) > 1), 0)
    cands = [st for st in find_loops(stmts) if loop_line(st) == lo]
    if len(cands) != 1:
        sys.exit(f"{cid}: {len(cands)} compiled loops on lines {lo}-{hi}")
    loop = cands[0]
    body = fn.block_stmts(loop["kind"]["Loop"])
    items = [h for h in fn.items if h in storage_live(body, nested=False)]
    carried_item = not items and c.get("fission")
    if c.get("flattened"):
        # psync rewrote `for a in xs { for b in f(a) { body } }` as one loop over the pairs
        # `(a, b)`, collected into a vector: each pair runs the inner body. So the template is the
        # inner loop's body, and its item `b` is pair n's, read as element n of a pseudo-local,
        # PAIRS, for psync's vector. The outer item `a` is the pair's other half, which this model
        # does not map: the inner body must not name it.
        inner = list(find_loops(body))
        if len(inner) != 1:
            sys.exit(f"{cid}: a flattened loop with {len(inner)} inner loops")
        outer_items = items
        loop = inner[0]
        body = fn.block_stmts(loop["kind"]["Loop"])
        items = [h for h in fn.items if h in storage_live(body, nested=False)]
        if len(items) != 1:
            sys.exit(f"{cid}: a flattened loop whose inner loop has items {items}")
        if set(outer_items) & mentions(body):
            sys.exit(f"{cid}: the inner body names the outer item {outer_items}, not modelled")
        H, A, apath = items[0], PAIRS, []
    elif carried_item:
        # A split `while` loop (fission) has no item of its own: psync's first loop collects each
        # iteration's carried binding into a vector, and the second, prefetched loop runs over its
        # elements. The item is that binding (found below, once the carried part is translated),
        # element i of the vector, which the pseudo-local COLLECTED stands for.
        H, A, apath = None, COLLECTED, []
    elif len(items) != 1 or fn.item_of.get(items[0]) not in fn.item_coll:
        sys.exit(f"{cid}: expected one item and its collection, got {items} and {fn.item_coll}")
    else:
        H = items[0]
        A, apath = fn.item_coll[fn.item_of[H]]
    if apath:
        sys.exit(f"{cid}: the collection is a projection {apath}, which LoopFootprint does not model")
    live = storage_live(body)
    prefix = [tuple(r) for r in c["prefix"]]
    covered = {x for a, b in prefix for x in range(a, b + 1)}
    rest_lines, run = [], None
    for x in range(lo + 1, hi):
        if x in covered:
            run = None
        elif run is None:
            run = [x, x]; rest_lines.append(run)
        else:
            run[1] = x

    def part(ranges):
        out = []
        for r in ranges:
            fn.node_index = 0
            out.append(fn.node(body, list(r), line_of))
        return relocate(L.seq(out))

    def relocate(x):
        """The return place `0.0.…` (exit slot of node 0) as the item's own exit slot."""
        if isinstance(x, tuple) and len(x) == 2 and x[0] == 0 and isinstance(x[1], list):
            return (EXIT, x[1][1:])
        if isinstance(x, tuple):
            return tuple(relocate(y) for y in x)
        return x

    carried = L.seq([])
    if c.get("fission"):
        # Fission (`loops.md`): the first loop is every statement before the first await, and a
        # leading `if` whose branch awaits contributes only its condition. By line: the body's
        # lines before the prefix; and on the prefix's first line, the statements before an `if`
        # there (its condition), which leave the prefix.
        p0 = min(a for a, _ in prefix)
        cond = []

        def find(ss):
            for i, st in enumerate(ss):
                k = st["kind"]
                if isinstance(k, dict) and "Switch" in k:
                    if (line_of(st) == p0 or any(line_of(x) == p0 for x in ss[:i])) \
                            and spec_call_in(k["Switch"]["branches"]):
                        cond.extend(x for x in ss[:i] if line_of(x) == p0)
                        return True
                    for b in fn.arms(k["Switch"]):
                        if find(b):
                            return True
            return False

        find(body)
        cut = {id(x) for x in cond}

        def without(ss):
            out = []
            for st in ss:
                if id(st) in cut:
                    continue
                k = st["kind"]
                if isinstance(k, dict) and "Switch" in k:
                    sw = dict(k["Switch"])
                    sw["branches"] = [dict(b, statements=without(b["statements"])) for b in sw["branches"]]
                    st = dict(st, kind={"Switch": sw})
                out.append(st)
            return out

        parts = [part([(lo + 1, p0 - 1)])] if p0 > lo + 1 else []
        parts.append(relocate(L.seq([x for x in (fn.statement(st["kind"]) for st in cond) if x is not None])))
        carried = L.seq(parts)
        body = without(body)
        rest_lines = [r for r in rest_lines if r[0] > p0]
    if c.get("flattened"):
        # The inner `for` line advances the inner iterator, which the loop over pairs has not.
        head = loop_line(loop)
        cut = []
        for a, b in rest_lines:
            if a <= head <= b:
                cut += [r for r in ([a, head - 1], [head + 1, b]) if r[0] <= r[1]]
            else:
                cut.append([a, b])
        rest_lines = cut
    # Each line is cut once: the prefix's and the rest's lines never meet (a line split by columns
    # is handled below, by span).
    if covered & {x for a, b in rest_lines for x in range(a, b + 1)}:
        sys.exit(f"{cid}: prefix and rest share lines")
    cols = [tuple(x) for x in c.get("prefix_cols", [])]
    if cols:
        # An await hoisted out of a statement's operands (`written += io(..).await`): on its
        # lines, the prefix is the compiled statements inside the awaited expression's span, and
        # the rest the others (the `+=`). Elsewhere, lines decide, as before.
        split = {x for a, _, b, _ in cols for x in range(a, b + 1)}
        span = line_of.span

        def in_cols(s):
            l0, c0, l1, c1 = span(s)
            return any((a, b) <= (l0, c0) and (l1, c1) <= (e, f) for a, b, e, f in cols)

        rest_cover = {x for a, b in rest_lines for x in range(a, b + 1)}

        def pick_pre(s):
            l = line_of(s)
            return in_cols(s) if l in split else l in covered

        def pick_rest(s):
            l = line_of(s)
            return not in_cols(s) if l in split else l in rest_cover

        def picked(pick):
            fn.node_index = 0
            return relocate(fn.node(body, None, line_of, pick))

        pre, rest = picked(pick_pre), picked(pick_rest)
        rest_lines = sorted(rest_lines + [[x, x] for x in sorted(split)])
    else:
        pre, rest = part(prefix), part(rest_lines)
    # Guards against a vacuous model. A prefix line inside a nested loop: psync flattened the
    # loops into one over pairs (`for a in xs { for b in f(a) { .. } }`), which the per-item model
    # of the outer loop does not describe. And an empty prefix: the cut found none of it.
    inner = [x for st in find_loops(body) for x in [st]]
    inner_lines = {line_of(x) for st in inner for x in walk_stmts(st["kind"]["Loop"]["statements"])}
    if inner_lines & covered:
        sys.exit(f"{cid}: prefix lines inside a nested loop (a flattened loop over pairs), not modelled")
    if not any_effect(pre):
        sys.exit(f"{cid}: the compiled prefix is empty")
    if carried_item:
        # The item: the one body local the carried part wholly writes and the prefix reads.
        bound = sorted((whole_writes(carried) & reads_of(pre)) & live)
        if len(bound) != 1:
            sys.exit(f"{cid}: a split loop carrying {bound}, not one binding")
        H = bound[0]
    whole = L.seq([carried, pre, rest])
    # A call's callee locals live in the frame region (`FRAME.site.j`): fresh on every call (Rust
    # initializes them before use, and borrowck keeps none past the call), so each item's own.
    frames = {L.FRAME} if any_call(whole) else set()
    Ls = sorted((live | fresh_locals(stmts, loop, fn, whole) | frames) - {H}) + [EXIT]
    if f"theorem {cid}_ok : PsyncLoop.checkLoop ({cid}.hiding {cid}_observed) = true" in certs_text:
        cert, note = f"({cid}.hiding {cid}_observed)", (
            f" `{cid}` is certified safe but for observed state: its check runs without the places\n"
            f"`{cid}_observed`, which the compiled model, under the specs, does not have.")
    elif f"theorem {cid}_ok : PsyncLoop.checkLoop {cid} = true" in certs_text:
        cert, note = cid, ""
    else:
        sys.exit(f"{cid}: Certs.lean proves no `checkLoop` for it")
    coll = ("psync's vector of the pairs of a loop in a loop, which the flattened loop runs over"
            if c.get("flattened") else
            "psync's vector of the carried binding, which the split loop's first half fills and "
            "its prefetched half runs over" if carried_item else "the collection")
    tex = cert.strip("()").replace(" ", "\\ ").replace("_", "\\_")
    print(f"""/-- The compiled prefix of `{c['function']}`'s loop (lines {c['prefix']}): one item's. -/
def pre_{cid} : Stmt :=
  {L.lstmt(pre)}

/-- The compiled rest of the loop (lines {rest_lines or 'none'}). -/
def rest_{cid} : Stmt :=
  {L.lstmt(rest)}

/-- The compiled carried part (fission: run for every item first; `.nop` without fission). -/
def carried_{cid} : Stmt :=
  {L.lstmt(carried)}

/-- The locals bound in the loop's body, each item's own; `{EXIT}` is the item's exit slot. -/
def locals_{cid} : List Nat := {Ls}

/-- $$\\mathrm{{loopHindK}}(\\mathtt{{{tex}}}) = \\mathsf{{true}}$$

For two different items (`_{H}`, the item, read as element i of `_{A}`, {coll}), every
pair of blocks that `{cid}` lets move past each other has disjoint footprints in the compiled
code, under the specs above.{note} -/
theorem {cid}_loopHindB :
    loopHindK prog.sum {cert} locals_{cid} {H} {A} {KEY} pre_{cid} rest_{cid} carried_{cid} = true := by decide

/-- **psync's prefetched loop in `{c['function']}`, compiled, as a step of the lane**: its certificate's
check (`{cid}_ok`) and `{cid}_loopHindB` are all `LoopRegion` needs, for any count of items. -/
def {cid}_region (n : Nat) (count : Mem → Nat) : PsyncLoop.LoopRegion (PsyncLane.SysInv.ofSys (memSys (prog.valid prog_valid) n)) :=
  PsyncLoop.LoopRegion.ofStmtsK (prog.valid prog_valid) n {cert} locals_{cid} {H} {A} {KEY} pre_{cid} rest_{cid} carried_{cid} count
    (Program.noKey prog_noKey) {cid}_loopHindB {cid}_ok
""")


SOURCE = []

if __name__ == "__main__":
    main()
