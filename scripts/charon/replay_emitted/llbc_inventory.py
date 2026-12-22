"""Inventory of a Charon >= 0.1.341 LLBC file: local functions, the constructs their bodies use,
and the external functions and types they reach. Read-only evidence for #1737; no Lean output.

Charon 0.1.341 hash-conses names as linked paths: `{"Value": [id, {"parent": p, "elem": e}]}` the
first time and `{"Deduplicated": id}` after. `llbc2lean.py` expects the older flat list of path
elements, which is why it stops with `KeyError: 0`."""
import json
import sys
from collections import Counter

NODES, TYPES = {}, {}
TY_KINDS = {"Adt", "Ref", "RawPtr", "Slice", "Array", "TypeVar", "FnDef", "FnPtr",
            "Scalar", "Literal", "Never", "DynTrait", "TraitType", "Error"}


def collect(x):
    if isinstance(x, dict):
        v = x.get("Value")
        if len(x) == 1 and isinstance(v, list) and len(v) == 2 and isinstance(v[1], dict):
            if set(v[1]) == {"parent", "elem"}:
                NODES.setdefault(v[0], v[1])
            elif len(v[1]) == 1 and next(iter(v[1])) in TY_KINDS:
                TYPES.setdefault(v[0], v[1])
        for y in x.values():
            collect(y)
    elif isinstance(x, list):
        for y in x:
            collect(y)


def path(n):
    """Flat path elements of a linked name, root first."""
    if n is None:
        return []
    node = NODES[n["Deduplicated"]] if "Deduplicated" in n else n["Value"][1]
    return path(node["parent"]) + [node["elem"]]


def show(p):
    return "::".join(e["Ident"][0] if "Ident" in e else next(iter(e)) for e in p)


def walk(x, kinds, calls, adts, names, seen, key=None):
    """Tags of every tagged node inside a body or signature, its call targets and the ADTs of its
    types. Hash-consed types are resolved once per function, so each type counts once."""
    if isinstance(x, dict):
        if "Deduplicated" in x and key in ("ty", "types", "inputs", "output"):
            k = x["Deduplicated"]
            if k not in seen and k in TYPES:
                seen.add(k)
                walk(TYPES[k], kinds, calls, adts, names, seen)
            return
        if len(x) == 1:
            kinds[next(iter(x))] += 1
        fn = x.get("func", {}).get("Regular", {}).get("kind", {}) if isinstance(x.get("func"), dict) else {}
        if "Fun" in fn:
            calls[names["Fun", fn["Fun"]]] += 1
        elif fn:
            calls[json.dumps(fn)[:60]] += 1
        a = x.get("Adt")
        if isinstance(a, dict) and "id" in a:
            i = a["id"]
            adts[names.get(("Type", i), str(i)) if isinstance(i, int)
                 else names.get(("Type", i.get("Adt")), json.dumps(i))] += 1
        for k, y in x.items():
            walk(y, kinds, calls, adts, names, seen, k)
    elif isinstance(x, list):
        for y in x:
            walk(y, kinds, calls, adts, names, seen, key)


def inventory(llbc):
    d = json.load(open(llbc))
    t = d["translated"]
    NODES.clear(), TYPES.clear()
    collect(t)
    names = {}
    for e in t["item_names"]:
        (k, i), = e["key"].items()
        names[k, i] = show(path(e["value"]))
    crate = t["crate_name"]
    out = {"charon_version": d["charon_version"], "has_errors": d["has_errors"], "crate": crate,
           "fun_decls": sum(1 for f in t["fun_decls"] if f), "local": {}}
    for f in t["fun_decls"]:
        if not f or not names["Fun", f["def_id"]].startswith(crate + "::"):
            continue
        kinds, calls, adts = Counter(), Counter(), Counter()
        body = f.get("body")
        walk([f["signature"], body], kinds, calls, adts, names, set())
        out["local"][names["Fun", f["def_id"]]] = {
            "body": next(iter(body)) if isinstance(body, dict) else body,
            "loops": kinds["Loop"], "switches": kinds["Switch"] + kinds["Match"],
            "calls": dict(sorted(calls.items())), "adts": dict(sorted(adts.items()))}
    called = {c for v in out["local"].values() for c in v["calls"] if not c.startswith(crate + "::")}
    bodies = {names["Fun", f["def_id"]]: f.get("body") for f in t["fun_decls"] if f}
    out["external"] = {c: next(iter(b)) if isinstance(b := bodies.get(c), dict) else b for c in sorted(called)}
    return out


if __name__ == "__main__":
    json.dump(inventory(sys.argv[1]), sys.stdout, indent=1, sort_keys=True)
    print()
