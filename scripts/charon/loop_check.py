"""Check llbc2lean's `Loop` case (#1274): translate a synthetic LLBC loop with an early return,
run the result under `exec`'s rules (Footprint.lean), and compare with the loop run directly.
`--mutant` drops the `ret` flag test after the loop; the check must then fail."""
import sys
import llbc2lean as L

F = {"(fun a _ => a)": lambda a, b: a, "(· + ·)": lambda a, b: a + b,
     "(fun a b => if a < b then 1 else 0)": lambda a, b: int(a < b),
     "(fun a b => if a = b then 1 else 0)": lambda a, b: int(a == b)}


def exec_(n, s, m):
    """`exec` of Footprint.lean on scalar places, fuel `n`."""
    if n == 0:
        return m
    t, m = s[0], dict(m)
    val = lambda o: o[1] if o[0] == "const" else m.get(o[1][0], 0)
    if t == "assign":
        m[s[1][0]] = F[s[2]](val(s[3]), val(s[4]))
        return m
    if t == "seq":
        return exec_(n - 1, s[2], exec_(n - 1, s[1], m))
    if t == "ite":
        return exec_(n - 1, s[2] if m.get(s[1][0], 0) else s[3], m)
    if t == "while":
        return exec_(n - 1, s, exec_(n - 1, s[2], m)) if m.get(s[1][0], 0) else m
    return m


pl = lambda k: {"kind": {"Local": k}}
cp = lambda k: {"Copy": pl(k)}
c = lambda v: {"Const": {"Value": [0, [{"Integer": {"U32": [0, str(v)]}}]]}}
st = lambda k: {"kind": k}
asg = lambda d, op, a, b: st({"Assign": [pl(d), {"BinaryOp": [op, a, b]}]})
mov = lambda d, a: st({"Assign": [pl(d), {"Use": [a]}]})
sw = lambda k, t, e: st({"Switch": {"data": {"scrutinee": {"Value": cp(k)}}, "branches": [t, e]}})
blk = lambda *ss: {"statements": list(ss)}
# locals: 0 ret, 1 n, 2 bad, 3 s, 4 i, 5 cond, 6 hit
# i = 0; loop { if i < n { if i == bad { return 1 } s = s + i; i = i + 1; continue } else { break } }
# s = s + 100; return 0
body = [mov(4, c(0)), st({"Loop": blk(
    asg(5, "Lt", cp(4), cp(1)),
    sw(5, blk(asg(6, "Eq", cp(4), cp(2)), sw(6, blk(mov(0, c(1)), st("Return")), blk()),
              asg(3, "Add", cp(3), cp(4)), asg(4, "Add", cp(4), c(1)), st({"Continue": 0})),
       blk(st({"Break": 0}))))}),
        asg(3, "Add", cp(3), c(100)), mov(0, c(0)), st("Return")]
decl = {"body": {"Structured": {"locals": {"arg_count": 3, "locals": [{"ty": {}}] * 7},
                                "body": blk(*body)}}}


def direct(n, bad):
    s = 0
    for i in range(n):
        if i == bad:
            return 1, s
        s += i
    return 0, s + 100


f = L.Fn(decl, {"by_id": {}, "local": {}})
t, _ = f.translate(body)
if "--mutant" in sys.argv:  # forget the early return: the rest runs after it too
    t = L.seq([x for x in [t] if x])
    def drop(s):
        if s[0] == "ite" and s[2] == ("nop",):
            return s[3]
        return (s[0],) + tuple(drop(x) if isinstance(x, tuple) and x and isinstance(x[0], str) and x[0] in ("seq", "ite", "while") else x for x in s[1:])
    t = drop(t)
bad = 0
for n in range(6):
    for b in range(7):
        m = exec_(200, t, {1: n, 2: b})
        if (m.get(0, 0), m.get(3, 0)) != direct(n, b):
            bad += 1
print("LOOP_CHECK_PASS" if bad == 0 else f"LOOP_CHECK_FAIL {bad}/42")
sys.exit(1 if bad else 0)
