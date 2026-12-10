#!/usr/bin/env python3
"""Check psync's Redis table against a real server's command flags.

Usage: redis-cli --json COMMAND > command.json; scripts/check-redis-table.py command.json
(or with no argument, it starts a throwaway redis-server through nix-shell).

Fails if psync would take a command that Redis flags `write` for a read. The classification is
`Config::verb` in psync-graph/src/effects/names.rs, mirrored here: psync's Redis tables first, then,
with `guess` on (the most permissive setting), the verb lists by whole name or first word; a
command that nothing names is a write. So a module command (`TS.ADD`, `BF.ADD`, `JSON.SET`) is
a write unless a list says otherwise. Commands with `-` in their names are skipped.
"""
import json, pathlib, re, subprocess, sys, tempfile

root = pathlib.Path(__file__).resolve().parent.parent
src = (root / "psync-graph/src/effects/names.rs").read_text()
def names(const):
    m = re.search(r"const %s: &\[&str\] = &\[(.*?)\];" % const, src, re.S)
    return set(re.findall(r'"([^"]+)"', m.group(1)))
L = {k: names(k) for k in ["READ_VERBS", "WRITE_VERBS", "ORDERED_VERBS",
                           "REDIS_READS", "REDIS_WRITES", "REDIS_ORDERED"]}

if len(sys.argv) > 1:
    data = json.load(open(sys.argv[1]))
else:
    with tempfile.TemporaryDirectory() as d:
        port = "16399"
        script = (f"redis-server --port {port} --save '' --appendonly no --daemonize yes --dir {d}"
                  f" --logfile {d}/log; sleep 1; redis-cli -p {port} --json COMMAND > {d}/c.json;"
                  f" redis-cli -p {port} shutdown nosave")
        subprocess.run(["nix-shell", "-p", "redis", "--run", script], check=True,
                       stdout=subprocess.DEVNULL)
        data = json.load(open(f"{d}/c.json"))
flags = {c[0].lower(): set(c[2]) for c in data}

def first_word(name):
    for p in ("try_", "async_"):
        if name.startswith(p):
            name = name[len(p):]
    return name.split("_")[0]

def psync_reads(c):
    """`Config::verb(c)` with `guess` on is a read; no match is `redis_of_chain`'s write."""
    w = first_word(c)
    for k in ["REDIS_ORDERED", "REDIS_WRITES", "REDIS_READS",
              "ORDERED_VERBS", "WRITE_VERBS", "READ_VERBS"]:
        if c in L[k] or w in L[k]:
            return k in ("REDIS_READS", "READ_VERBS")
    return False

bad = []
# Method names (`hset_nx`) are classified by name too: one listed as a read must not be a write.
for n in sorted(L["REDIS_READS"]):
    c = n.replace("_", "")
    if c in flags and "write" in flags[c]:
        bad.append(f"listed as a read, but Redis flags it write: {n}")
for c, f in sorted(flags.items()):
    if "write" in f and "-" not in c and psync_reads(c):
        bad.append(f"Redis flags it write, but psync takes it for a read: {c}")
writes = sum("write" in f for f in flags.values())
print(f"{len(flags)} commands, {writes} writes; {len(bad)} problem(s)")
for b in bad:
    print("  " + b)
sys.exit(1 if bad else 0)
