"""Check llbc2lean's unrolling of `core::array::Index::index` (#1274): translate a synthetic LLBC
`r = &*a; p = index(r, i); out = *p` on `[u32; 3]`, run it under `exec`'s rules (Footprint.lean,
places with paths), and compare with `a[i]` for every `i < 5` (out of bounds: Rust panics, the
model writes nothing). `--mutant` makes every index element 0; the check must then fail."""
import sys
import llbc2lean as L

L.INDEX_MUTANT = "--mutant" in sys.argv
F = {"(fun a _ => a)": lambda a, b: a, "(fun a b => if a = b then 1 else 0)": lambda a, b: int(a == b)}


def exec_(n, s, m):
    """`exec` of Footprint.lean, memory keyed by place `(local, path)`, fuel `n`."""
    if n == 0:
        return m
    t, m = s[0], dict(m)
    key = lambda p: (p[0], tuple(p[1]))
    val = lambda o: o[1] if o[0] == "const" else m.get(key(o[1]), 0)
    if t == "assign":
        m[key(s[1])] = F[s[2]](val(s[3]), val(s[4]))
        return m
    if t == "seq":
        return exec_(n - 1, s[2], exec_(n - 1, s[1], m))
    if t == "ite":
        return exec_(n - 1, s[2] if m.get(key(s[1]), 0) else s[3], m)
    return m


pl = lambda k: {"kind": {"Local": k}}
deref = lambda k: {"kind": {"Projection": [pl(k), "Deref"]}}
cst = lambda v: {"Value": [0, [{"Integer": {"U32": [0, str(v)]}}]]}
st = lambda k: {"kind": k}
# locals: 0 out, 1 a: &[u32; 3], 2 i, 3 r, 4 p
body = [st({"Assign": [pl(3), {"Ref": {"place": deref(1)}}]}),
        st({"Call": {"call": {"func": {"Regular": {"kind": {"Fun": 9}, "generics": {"const_generics": [cst(3)]}}},
                              "args": [{"Move": pl(3)}, {"Copy": pl(2)}]}, "dest": pl(4)}}),
        st({"Assign": [pl(0), {"Use": [{"Copy": deref(4)}]}]}), st("Return")]
decl = {"body": {"Structured": {"locals": {"arg_count": 2, "locals": [{"ty": {}}] * 5}, "body": {"statements": body}}}}
f = L.Fn(decl, {"by_id": {9: {"item_meta": {"name": [{"Ident": ["index", 0]}]}}}, "local": {}})
t, _ = f.translate(body)
arr = [7, 11, 13]
bad = 0
for i in range(5):
    m = exec_(50, t, {(1, (0,)): 7, (1, (1,)): 11, (1, (2,)): 13, (2, ()): i})
    if m.get((0, ()), 0) != (arr[i] if i < 3 else 0):
        bad += 1
print("INDEX_CHECK_PASS" if bad == 0 else f"INDEX_CHECK_FAIL {bad}/5")
sys.exit(1 if bad else 0)
