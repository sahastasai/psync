#!/usr/bin/env python3
"""Translate Charon's LLBC (structured MIR) of a crate into the MIR fragment of verify/Footprint.lean.

    charon cargo --preset=aeneas          # in the crate: writes <crate>.llbc
    llbc2lean.py drain.llbc callers > verify/CharonDrain.lean

For every function of the crate with a body, it emits a `Stmt`, computes its summary as the least
fixed point of `fp` (as psync-driver does), and writes a `Program`. For the function named on the
command line, it takes the calls among its top-level statements as the statements of a schedule
that runs them all in one level, and writes a certificate whose nodes are their footprints. Lean
then decides, independently of this script, that the summaries pass the link check, that the
certificate covers the footprints and that `check` accepts it, and `mir_schedule_sound` applies.

The translation follows the borrow checker's naming of places:
- a reference local `_4 = &mut (*s).a` (and reborrows `_3 = &mut *_4`) is resolved to the place it
  borrows, so `*_3` is `(*s).a`;
- a parameter `x: &mut T` is a place of the callee, `(x, [])`; at a call, `σ` maps it to the place
  the argument borrows, the callee's `_0` to the call's destination, and its other locals to fresh
  places of the caller;
- `if` with an early `return` in one branch takes the rest of the block into the other branch.
Values are integers: the footprint theorems do not depend on them. Scalar by-value parameters get their
value in the callee's frame place before the call. Unsupported (an error): by-value aggregates, nested loops, `dyn` and function pointers, calls of body-less
functions other than arithmetic, and unwinding, which the fragment does not model.
"""
import json, sys

PURE_INTRINSICS = {"wrapping_add": "(· + ·)", "wrapping_sub": "(· - ·)", "wrapping_mul": "(· * ·)"}
BINOPS = {"Add": "(· + ·)", "Sub": "(· - ·)", "Mul": "(· * ·)",
          "Eq": "(fun a b => if a = b then 1 else 0)", "Ne": "(fun a b => if a ≠ b then 1 else 0)",
          "Lt": "(fun a b => if a < b then 1 else 0)", "Le": "(fun a b => if a ≤ b then 1 else 0)",
          "Gt": "(fun a b => if a > b then 1 else 0)", "Ge": "(fun a b => if a ≥ b then 1 else 0)",
          # Unsigned `/` and `%`: Rust panics on a zero divisor, where `Nat` gives 0 and `a`; the
          # model then goes on, doing more than the program, which only adds effects.
          "Div": "(· / ·)", "Rem": "(· % ·)"}
# A callee's own locals at call site k live in the caller's frame region: local j at FRAME.k.j,
# and the callee's frame region at FRAME.k. Summaries widen every frame place to FRAME, which
# covers them all (covering is by prefix), so summaries of recursive functions stay finite.
FRAME = 999
INDEX_MUTANT = False
BYVALUE_MUTANT = False  # replay_check's mutant: drop the by-value copies


class Unsupported(Exception):
    pass


class NeedIndex(Exception):
    """A place derefs `core::array::Index::index(&a, i)` with `i` not yet chosen."""


DEDUP = {}
TYPES = {}  # deduplicated types: id -> type (a separate id space from constants)
TYPE_KINDS = {"Scalar", "Literal", "Adt", "Ref", "Array", "Slice", "RawPtr", "Never", "TypeVar"}


def const_kind(c):
    """A constant's kind: `[kind, ty]` up to Charon 0.1.330, `{"kind", "ty"}` in 0.1.341."""
    if isinstance(c, list) and c and isinstance(c[0], dict):
        return c[0]
    if isinstance(c, dict) and set(c) == {"kind", "ty"} and isinstance(c["kind"], dict):
        return c["kind"]
    return None


def collect_dedup(x):
    """Charon hash-conses values: `{"Value": [id, x]}` the first time, `{"Deduplicated": id}`
    after. Record every first occurrence (types may be recursive, so nothing is expanded)."""
    if isinstance(x, dict):
        v = x.get("Value")
        # Ids are per kind of value; only constants are needed here.
        if len(x) == 1 and isinstance(v, list) and len(v) == 2 and isinstance(v[0], int) \
                and set(const_kind(v[1]) or ()) & {"Integer", "Bool"}:
            DEDUP.setdefault(v[0], v[1])
        if (len(x) == 1 and isinstance(v, list) and len(v) == 2 and isinstance(v[0], int)
                and isinstance(v[1], dict) and len(v[1]) == 1 and set(v[1]) <= TYPE_KINDS):
            TYPES.setdefault(v[0], v[1])
        for y in x.values():
            collect_dedup(y)
    elif isinstance(x, list):
        for y in x:
            collect_dedup(y)


def flatten_names(d):
    """Charon 0.1.341 hash-conses names as linked paths, `{"Value": [id, {"parent", "elem"}]}` then
    `{"Deduplicated": id}`; rewrite them to the flat lists of path elements older versions emit."""
    nodes = {}

    def collect(x):
        if isinstance(x, dict):
            v = x.get("Value")
            if len(x) == 1 and isinstance(v, list) and len(v) == 2 and isinstance(v[1], dict) \
                    and set(v[1]) == {"parent", "elem"}:
                nodes.setdefault(v[0], v[1])
            for y in x.values():
                collect(y)
        elif isinstance(x, list):
            for y in x:
                collect(y)

    def path(n):
        if n is None:
            return []
        n = nodes[n["Deduplicated"]] if "Deduplicated" in n else n["Value"][1]
        return path(n["parent"]) + [n["elem"]]

    collect(d)
    for f in d["fun_decls"]:
        if f and isinstance(f["item_meta"]["name"], dict):
            f["item_meta"]["name"] = path(f["item_meta"]["name"])


def name_of(f):
    """The item's own name; a compiler-made item (a promoted constant's initializer) is named
    after its kind and the function it was made in."""
    last = f["item_meta"]["name"][-1]
    if "Ident" in last:
        return last["Ident"][0]
    kind = next(iter(last.values()))[0]
    owner = [x["Ident"][0] for x in f["item_meta"]["name"] if "Ident" in x][-1]
    return f"{owner}_{kind}_{f['def_id']}"


def const_value(c):
    if "Deduplicated" in c:
        c = {"Value": [c["Deduplicated"], DEDUP[c["Deduplicated"]]]}
    v = const_kind(c["Value"][1]) if "Value" in c else None
    if v and "Integer" in v:
        return int(list(v["Integer"].values())[0][1])
    if v and "Bool" in v:
        return int(v["Bool"])
    raise Unsupported(f"constant {json.dumps(c)[:80]}")


class Fn:
    def __init__(self, decl, ids):
        self.decl, self.ids = decl, ids
        body = decl["body"]["Structured"]
        self.arg_count = body["locals"]["arg_count"]
        self.locals = body["locals"]["locals"]
        self.refs = {}  # reference local -> place it borrows
        self.idx = {}  # `&a[i]` local -> (place of a, operand i, length of a)
        self.pick = {}  # `&a[i]` local -> the element chosen while unrolling
        self.sites = 0
        self.block = body["body"]

    def is_ref(self, k):
        ty = json.dumps(self.locals[k]["ty"])
        return '"Ref"' in ty

    def is_scalar(self, k):
        ty = self.locals[k]["ty"]
        if "Deduplicated" in ty:
            ty = TYPES.get(ty["Deduplicated"], {})
        elif "Value" in ty:
            ty = ty["Value"][1]
        return bool(set(ty) & {"Scalar", "Literal"})

    def place(self, p):
        k = p["kind"]
        if "Local" in k:
            return (k["Local"], [])
        base, proj = k["Projection"]
        if proj == "Deref":
            b = base["kind"]
            if "Local" in b:
                l = b["Local"]
                if l in self.idx:
                    if l not in self.pick:
                        raise NeedIndex(l)
                    n, path = self.idx[l][0]
                    return (n, path + [self.pick[l]])
                if l in self.refs:
                    return self.refs[l]
                if 1 <= l <= self.arg_count:
                    return (l, [])  # a reference parameter: the callee's own place
            raise Unsupported(f"deref of {json.dumps(b)[:80]}")
        if "Field" in proj:
            n, path = self.place(base)
            return (n, path + [proj["Field"][1]])
        raise Unsupported(f"projection {proj}")

    def operand(self, o):
        if "Const" in o:
            return ("const", const_value(o["Const"]))
        (_, p), = [(k, v) for k, v in o.items() if k in ("Copy", "Move")]
        p = p[0] if isinstance(p, list) else p
        return ("place", self.place(p))

    def block_stmts(self, block):
        return block["statements"]

    def fresh(self):
        """A local the source does not have (a loop's flags)."""
        self.extra = getattr(self, "extra", 0) + 1
        return (len(self.locals) + self.extra - 1, [])

    def translate(self, stmts, flags=None):
        """A list of LLBC statements -> a Stmt (as a tree); handles early returns. Inside a loop,
        `flags = (go, ret)`: `break` clears `go`, `return` clears `go` and sets `ret`, and the
        rest after the loop runs only if `ret` is clear. The second result says the list left
        its block (return, break, continue), so nothing after it runs."""
        out = []
        for i, s in enumerate(stmts):
            kind = s["kind"]
            if kind == "Return":
                if flags:
                    out += [setc(flags[0], 0), setc(flags[1], 1)]
                return seq(out), True
            if isinstance(kind, dict) and ("Break" in kind or "Continue" in kind):
                if flags is None or kind.get("Break", kind.get("Continue")) != 0:
                    raise Unsupported(f"{list(kind)[0]} out of an enclosing loop")
                if "Break" in kind:
                    out.append(setc(flags[0], 0))
                return seq(out), True
            if isinstance(kind, dict) and "Loop" in kind:
                if flags:
                    raise Unsupported("nested loop")
                go, ret = self.fresh(), self.fresh()
                body, _ = self.translate(self.block_stmts(kind["Loop"]), (go, ret))
                rest, _ = self.translate(stmts[i + 1:])
                out += [setc(go, 1), setc(ret, 0), ("while", go, body), ("ite", ret, ("nop",), rest)]
                return seq(out), True
            if isinstance(kind, dict) and "Switch" in kind:
                sw = kind["Switch"]
                scrutinee = sw["data"]["scrutinee"]
                if "Value" not in scrutinee:
                    raise Unsupported(f"switch on {next(iter(scrutinee))} (enum match)")
                c = self.operand(scrutinee["Value"])
                if c[0] != "place":
                    raise Unsupported("constant condition")
                branches = sw["branches"]
                # `if c {b0} else {b1}`: the `false` value selects branch 1.
                rest = stmts[i + 1:]
                arms = []
                for b in branches:
                    # The arm runs on into `rest` unless it leaves the block first.
                    arms.append(self.translate(self.block_stmts(b) + rest, flags)[0])
                out.append(("ite", c[1], arms[0], arms[1]))
                return seq(out), True
            st = self.statement(kind)
            if st is not None:
                out.append(st)
        return seq(out), False

    def statement(self, kind):
        """A statement; one that uses `a[i]` for a dynamic `i` is unrolled over the elements:
        `if i = 0 then s[a.0] else if i = 1 … else nop`. Rust panics on `i ≥ len`; the model
        does nothing there (panics are not modelled, as for overflow)."""
        try:
            return self.statement1(kind)
        except NeedIndex as e:
            l = e.args[0]
        base, i, n = self.idx[l]
        if i[0] == "const":
            self.pick[l] = i[1]
            try:
                return self.statement(kind)
            finally:
                del self.pick[l]
        t = ("nop",)
        for k in reversed(range(n)):
            self.pick[l] = k
            try:
                sk = self.statement(kind)
            finally:
                del self.pick[l]
            c = self.fresh()
            t = seq([("assign", c, BINOPS["Eq"], i, ("const", k)), ("ite", c, sk or ("nop",), t)])
        return t

    def statement1(self, kind):
        if isinstance(kind, str) or "StorageLive" in kind or "StorageDead" in kind:
            return None
        if "FakeRead" in kind.get("Borrowck", {}):  # a borrow-checker marker, no runtime effect
            return None
        if "Assign" in kind:
            dst, rv = kind["Assign"]
            if "Aggregate" in rv and rv["Aggregate"][1] == []:
                return None  # `_0 = ()`
            if "Ref" in rv:
                d = dst["kind"]
                if "Local" not in d:
                    raise Unsupported("reference stored through a projection")
                self.refs[d["Local"]] = self.place(rv["Ref"]["place"])
                return None
            d = self.place(dst)
            if "Use" in rv:
                return ("assign", d, "(fun a _ => a)", self.operand(rv["Use"][0]), ("const", 0))
            if "BinaryOp" in rv:
                op, a, b = rv["BinaryOp"]
                op = op if isinstance(op, str) else list(op)[0]
                if op not in BINOPS:
                    raise Unsupported(f"binary operator {op}")
                return ("assign", d, BINOPS[op], self.operand(a), self.operand(b))
            if "UnaryOp" in rv:
                op, a = rv["UnaryOp"]
                # A cast to an unsigned integer of w bits keeps the value mod 2^w (values are
                # naturals: unsigned). No other unary operator yet.
                to = op.get("Cast", {}).get("Scalar", {}).get("Integer", {}).get("Unsigned") \
                    if isinstance(op, dict) else None
                bits = {"U8": 8, "U16": 16, "U32": 32, "U64": 64, "U128": 128}.get(to)
                if bits is None:
                    raise Unsupported(f"unary operator {op}")
                return ("assign", d, f"(fun a _ => a % {2 ** bits})", self.operand(a), ("const", 0))
            raise Unsupported(f"rvalue {list(rv)}")
        if "Call" in kind:
            call = kind["Call"]
            func = call["call"]["func"]["Regular"]["kind"]
            if "Fun" not in func:
                raise Unsupported("call of a trait method or function pointer")
            callee = func["Fun"]
            args = [self.operand(a) for a in call["call"]["args"]]
            dest = self.place(call["dest"])
            target = self.ids["by_id"][callee]
            if callee not in self.ids["local"]:
                n = name_of(target)
                if n == "index" and len(args) == 2 and args[0][0] == "place" \
                        and args[0][1][0] in self.refs and "Local" in call["dest"]["kind"]:
                    # `&a[i]` on `[T; N]`: N is the call's const generic.
                    cg = call["call"]["func"]["Regular"]["generics"]["const_generics"]
                    if len(cg) != 1:
                        raise Unsupported("index of a non-array")
                    if INDEX_MUTANT:  # the check's mutant: always element 0
                        args[1] = ("const", 0)
                    self.idx[call["dest"]["kind"]["Local"]] = \
                        (self.refs[args[0][1][0]], args[1], const_value(cg[0]))
                    return None
                if n in PURE_INTRINSICS and len(args) == 2:
                    return ("assign", dest, PURE_INTRINSICS[n], args[0], args[1])
                raise Unsupported(f"call of body-less {n}")
            sigma, copies = {0: dest}, []
            site = self.sites + 1
            for j, a in enumerate(args, start=1):
                if a[0] == "place" and not a[1][1] and a[1][0] in self.refs:
                    sigma[j] = self.refs[a[1][0]]  # a reference: pass the place it borrows
                elif a[0] == "const" or (not a[1][1] and self.is_scalar(a[1][0])):
                    # A scalar by value: the callee's parameter stays its frame place, which
                    # gets the value just before the call.
                    copies.append(setc(frame(site, j), a[1]) if a[0] == "const" else
                                  ("assign", frame(site, j), "(fun a _ => a)", a, ("const", 0)))
                else:
                    raise Unsupported("by-value non-scalar argument to the crate's function")
            self.sites = site
            if BYVALUE_MUTANT:
                copies = []
            return seq(copies + [("call", self.ids["local"][callee], sigma, site)])
        raise Unsupported(f"statement {list(kind)}")


def setc(p, v):
    """`p := v`, a constant."""
    return ("assign", p, "(fun a _ => a)", ("const", v), ("const", 0))


def seq(xs):
    xs = [x for x in xs if x is not None]
    if not xs:
        return ("nop",)
    t = xs[-1]
    for x in reversed(xs[:-1]):
        t = ("seq", x, t)
    return t


# --- footprints, as `fp` in Footprint.lean -------------------------------------------------

def frame(site, n):
    return (FRAME, [site]) if n == FRAME else (FRAME, [site, n])


def subst(sigma, site, p):
    n, path = p
    base = sigma.get(n, frame(site, n))
    return (base[0], base[1] + path)


def fp(S, s):
    tag = s[0]
    if tag == "nop":
        return [], []
    if tag == "assign":
        _, d, _, a, b = s
        return [x[1] for x in (a, b) if x[0] == "place"], [d]
    if tag == "seq":
        r1, w1 = fp(S, s[1]); r2, w2 = fp(S, s[2])
        return r1 + r2, w1 + w2
    if tag == "ite":
        r1, w1 = fp(S, s[2]); r2, w2 = fp(S, s[3])
        return [s[1]] + r1 + r2, w1 + w2
    if tag == "while":
        r, w = fp(S, s[2])
        return [s[1]] + r, w
    if tag == "call":
        _, f, sigma, site = s
        r, w = S[f]
        return [subst(sigma, site, p) for p in r], [subst(sigma, site, p) for p in w]
    raise ValueError(tag)


def pre(p, q):
    return p[0] == q[0] and q[1][:len(p[1])] == p[1]


def normalize(ps, widen=False):
    """Keep the places not contained in another one, deduplicated (a summary covers what it
    contains). `widen`: frame places become FRAME."""
    ps = sorted({(p[0], () if widen and p[0] == FRAME else tuple(p[1])) for p in ps})
    ps = [(n, list(t)) for n, t in ps]
    return [p for p in ps if not any(q != p and pre(q, p) for q in ps)]


def summaries(bodies):
    S = [([], []) for _ in bodies]
    while True:
        new = []
        for b in bodies:
            r, w = fp(S, b)
            new.append((normalize(r + w, True), normalize(w, True)))
        if new == S:
            return S
        S = new


# --- Lean output ----------------------------------------------------------------------------

def lpl(p):
    return f"({p[0]}, [{', '.join(map(str, p[1]))}])"


def lop(o):
    return f"(.place {lpl(o[1])})" if o[0] == "place" else f"(.const {o[1]})"


def lsigma(sigma, site):
    cases = " | ".join(f"{k} => {lpl(v)}" for k, v in sorted(sigma.items()))
    return (f"(fun k => match k with | {cases} | j => "
            f"if j = {FRAME} then ({FRAME}, [{site}]) else ({FRAME}, [{site}, j]))")


def lstmt(s, ind="  "):
    tag = s[0]
    if tag == "nop":
        return ".nop"
    if tag == "assign":
        _, d, f, a, b = s
        return f"(.assign {lpl(d)} {f} {lop(a)} {lop(b)})"
    if tag == "seq":
        return f"(.seq {lstmt(s[1], ind)}\n{ind}  {lstmt(s[2], ind + '  ')})"
    if tag == "ite":
        return f"(.ite {lpl(s[1])}\n{ind}  {lstmt(s[2], ind + '  ')}\n{ind}  {lstmt(s[3], ind + '  ')})"
    if tag == "while":
        return f"(.while {lpl(s[1])}\n{ind}  {lstmt(s[2], ind + '  ')})"
    if tag == "call":
        _, f, sigma, site = s
        return f"(.call {f} {lsigma(sigma, site)})"
    raise ValueError(tag)


def lfp(f):
    r, w = f
    return f"([{', '.join(map(lpl, r))}], [{', '.join(map(lpl, w))}])"


def enc(p):
    return [p[0]] + p[1]


def flatten(s):
    return flatten(s[1]) + flatten(s[2]) if s[0] == "seq" else [s]


def main():
    path, entry = sys.argv[1], sys.argv[2]
    d = json.load(open(path))["translated"]
    collect_dedup(d)
    flatten_names(d)
    crate = d["crate_name"]
    by_id = {f["def_id"]: f for f in d["fun_decls"] if f}
    local = [f for f in d["fun_decls"]
             if f and f["item_meta"]["name"][0] == {"Ident": [crate, 0]} and "Structured" in (f.get("body") or {})]
    ids = {"by_id": by_id, "local": {f["def_id"]: i for i, f in enumerate(local)}}
    fns = [Fn(f, ids) for f in local]
    bodies = []
    for fn in fns:
        try:
            body, _ = fn.translate(fn.block_stmts(fn.block))
        except Unsupported as e:
            sys.exit(f"{name_of(fn.decl)}: unsupported: {e}")
        bodies.append(body)
    S = summaries(bodies)
    names = [name_of(f) for f in local]
    k = names.index(entry)
    calls = [s for s in flatten(bodies[k]) if s[0] == "call"]
    nodes = []
    for s in calls:
        r, w = fp(S, s)
        nodes.append(([enc(p) for p in normalize(r)], [enc(p) for p in normalize(w)]))

    print(f"""import Footprint

/-!
# `{crate}`, from Rust through Charon

Generated by `scripts/charon/llbc2lean.py` from Charon's LLBC of the crate `{crate}`
(`scripts/charon/{crate}/src/lib.rs`). Do not edit. Functions: {', '.join(f'{i} = `{n}`' for i, n in enumerate(names))}.

The summaries were computed by the script; Lean decides on its own that they pass the link check,
that the certificate for `{entry}`'s calls covers their footprints, and that `check` accepts it.
-/

namespace PsyncCharon.{crate.capitalize()}

open PsyncFootprint PsyncCert PsyncWorld
""")
    for i, (n, b) in enumerate(zip(names, bodies)):
        print(f"/-- The body of `{n}`, from LLBC. -/\ndef body{i} : Stmt :=\n  {lstmt(b)}\n")
        print(f"/-- The summary of `{n}`: places it may touch, places it may write. -/\ndef sum{i} : Fp := {lfp(S[i])}\n")
    print("def prog : Program := ⟨[" + ", ".join(f"(body{i}, sum{i})" for i in range(len(bodies))) + "]⟩\n")
    print("""/-- $$\\mathrm{validB}(\\mathrm{prog}) = \\mathrm{true}$$

**The link check passes** on the compiled crate: every summary covers its body. -/
theorem prog_valid : prog.validB = true := by decide
""")
    print(f"/-- The calls of `{entry}`, as the statements of a schedule. -/\ndef st : Nat → Stmt")
    for i, s in enumerate(calls):
        print(f"  | {i} => {lstmt(s)}")
    print("  | _ => .nop\n")
    nl = ", ".join(f"⟨[{', '.join(str(p).replace(' ', '') for p in r)}], [{', '.join(str(p).replace(' ', '') for p in w)}]⟩" for r, w in nodes)
    level = ", ".join(f"[{i}]" for i in range(len(calls)))
    print(f"""/-- All of `{entry}`'s calls in one level. -/
def cert : Cert where
  nodes := [{nl}]
  levels := [[{level}]]

/-- $$\\mathrm{{check}}(\\mathrm{{cert}}) = \\mathrm{{true}}$$ -/
theorem cert_ok : check cert = true := by decide

/-- $$\\forall i,\\ \\mathrm{{CoversNode}}(\\mathrm{{cert}}_i, \\mathrm{{fp}}(\\mathrm{{st}}_i))$$ -/
theorem cert_covers : ∀ i, CoversNode (cert.node i) (fp prog.sum (st i)) := by
  intro i
  match i with""")
    for i in range(len(calls)):
        print(f"  | {i} => unfold CoversNode; decide")
    print(f"""  | _ + {len(calls)} => exact ⟨fun _ h => by simp [st, fp] at h, fun _ h => by simp [st, fp] at h⟩

/-- $$\\mathrm{{run}}(\\mathrm{{schedule}}) = \\mathrm{{run}}(\\mathrm{{st}}_0; \\dots)$$

**`{entry}`'s calls in one level equal the calls in order**, for every fuel and every memory. -/
theorem schedule_sound (n : Nat) {{ms : List (List Stmt)}}
    (hx : Execs (cert.levels.map (List.map (List.map st))) ms) (m : Mem) :
    (memSys (prog.valid prog_valid) n).runAll ms.flatten m =
      (memSys (prog.valid prog_valid) n).runAll ((List.range cert.nodes.length).map st) m :=
  mir_schedule_sound (prog.valid prog_valid) n cert st cert_covers cert_ok hx m

end PsyncCharon.{crate.capitalize()}""")


if __name__ == "__main__":
    main()
