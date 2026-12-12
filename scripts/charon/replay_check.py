"""Check llbc2lean's by-value scalar arguments (#1274): translate replay/replay.llbc, run `replay`
under `exec`'s rules (Footprint.lean: calls substitute σ into the callee's body, fuel), and compare
`(ret, *s, *err)` with `replay` run directly, for every `ok ∈ {0,1}³`, `val ∈ {0,1,2}³`, `s, err < 2`.
`--mutant` drops the copy of a by-value argument into the callee's frame; the check must fail."""
import itertools, json, os, sys
import llbc2lean as L

L.BYVALUE_MUTANT = "--mutant" in sys.argv
F = {"(fun a _ => a)": lambda a, b: a, "(· + ·)": lambda a, b: a + b,
     "(fun a b => if a = b then 1 else 0)": lambda a, b: int(a == b),
     "(fun a b => if a < b then 1 else 0)": lambda a, b: int(a < b)}


def subst(sig, p):
    b = sig(p[0])
    return (b[0], b[1] + p[1])


def ssubst(sig, s):
    t = s[0]
    if t == "assign":
        o = lambda x: ("place", subst(sig, x[1])) if x[0] == "place" else x
        return ("assign", subst(sig, s[1]), s[2], o(s[3]), o(s[4]))
    if t == "seq":
        return ("seq", ssubst(sig, s[1]), ssubst(sig, s[2]))
    if t in ("ite", "while"):
        return (t, subst(sig, s[1])) + tuple(ssubst(sig, x) for x in s[2:])
    if t == "call":
        return ("call", s[1], lambda k, f=s[2]: subst(sig, f(k)))
    return s


def callsig(sigma, site):
    return lambda k: sigma.get(k, L.frame(site, k))


def exec_(P, n, s, m):
    if n == 0:
        return m
    t, key = s[0], (lambda p: (p[0], tuple(p[1])))
    val = lambda o: o[1] if o[0] == "const" else m.get(key(o[1]), 0)
    if t == "assign":
        m = dict(m); m[key(s[1])] = F[s[2]](val(s[3]), val(s[4])); return m
    if t == "seq":
        return exec_(P, n - 1, s[2], exec_(P, n - 1, s[1], m))
    if t == "ite":
        return exec_(P, n - 1, s[2] if m.get(key(s[1]), 0) else s[3], m)
    if t == "while":
        return exec_(P, n - 1, s, exec_(P, n - 1, s[2], m)) if m.get(key(s[1]), 0) else m
    if t == "call":
        sig = s[2] if callable(s[2]) else callsig(s[2], s[3])
        return exec_(P, n - 1, ssubst(sig, P[s[1]]), m)
    return m


def direct(ok, val, s, err):
    for i in range(3):
        if ok[i] == 0:
            return 1, s, val[i]
        s += val[i]
    return 0, s, err


d = json.load(open(os.path.join(os.path.dirname(__file__), "replay", "replay.llbc")))["translated"]
L.collect_dedup(d)
local = [f for f in d["fun_decls"] if f and f["item_meta"]["name"][0] == {"Ident": [d["crate_name"], 0]}
         and "Structured" in (f.get("body") or {})]
ids = {"by_id": {f["def_id"]: f for f in d["fun_decls"] if f}, "local": {f["def_id"]: i for i, f in enumerate(local)}}
fns = [L.Fn(f, ids) for f in local]
P = [fn.translate(fn.block_stmts(fn.block))[0] for fn in fns]
k = [L.name_of(f) for f in local].index("replay")
bad = total = 0
for ok in itertools.product((0, 1), repeat=3):
    for val in itertools.product((0, 1, 2), repeat=3):
        for s0, e0 in itertools.product((0, 1), repeat=2):
            m = {(1, (j,)): ok[j] for j in range(3)} | {(2, (j,)): val[j] for j in range(3)} | {(3, ()): s0, (4, ()): e0}
            m = exec_(P, 400, P[k], m)
            total += 1
            bad += (m.get((0, ()), 0), m.get((3, ()), 0), m.get((4, ()), 0)) != direct(ok, val, s0, e0)
print(f"REPLAY_CHECK_{'PASS' if bad == 0 else 'FAIL'} {bad}/{total}")
sys.exit(bad != 0)
