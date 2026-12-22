"""List what the Charon 0.1.341 LLBC of `replay` calls and which statement kinds it uses (#1737)."""
import collections, json, sys

d = json.load(open(sys.argv[1]))["translated"]
NAMES = {}  # dedup id -> {parent, elem}


def scan(x):
    if isinstance(x, dict):
        v = x.get("Value")
        if len(x) == 1 and isinstance(v, list) and len(v) == 2 and isinstance(v[1], dict) and "elem" in v[1]:
            NAMES.setdefault(v[0], v[1])
        for y in x.values():
            scan(y)
    elif isinstance(x, list):
        for y in x:
            scan(y)


def path(n):
    if n is None:
        return []
    if "Deduplicated" in n:
        n = NAMES[n["Deduplicated"]]
    elif "Value" in n:
        n = n["Value"][1]
    e = n["elem"]
    s = e["Ident"][0] if "Ident" in e else ("<impl>" if "Impl" in e else next(iter(e)))
    return path(n["parent"]) + [s]


scan(d)
fun = {i["key"]["Fun"]: "::".join(path(i["value"])) for i in d["item_names"] if "Fun" in i["key"]}
(rep,) = [f for f in d["fun_decls"] if f and fun.get(f["def_id"]) == "replay_emitted::replay"]
calls, kinds = collections.Counter(), collections.Counter()


def walk(x):
    if isinstance(x, dict):
        if "kind" in x and isinstance(x["kind"], dict) and len(x["kind"]) == 1:
            kinds[next(iter(x["kind"]))] += 1
        f = x.get("func")
        if isinstance(f, dict) and "Regular" in f:
            k = f["Regular"].get("kind", {})
            fid = k.get("Fun")
            calls[fun.get(fid, json.dumps(k)[:80])] += 1
        for y in x.values():
            walk(y)
    elif isinstance(x, list):
        for y in x:
            walk(y)


walk(rep["body"])
print("statement/terminator kinds:", dict(sorted(kinds.items())))
for c, n in sorted(calls.items()):
    print(f"call {n}x {c}")
