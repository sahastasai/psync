#!/usr/bin/env python3
"""Check psync's Redis table against a real server's command flags.

Usage: redis-cli --json COMMAND > command.json; scripts/check-redis-table.py command.json
(or with no argument, it starts a throwaway redis-server through nix-shell).

Fails if psync lists a command as a read that Redis flags `write`, or if a command Redis flags
`write` is neither in psync's lists nor starts with a write verb (psync's default would then
guess a read, and run it before a `?`). Commands with `-` in their names cannot be method names
and are skipped.
"""
import json, pathlib, re, subprocess, sys, tempfile

root = pathlib.Path(__file__).resolve().parent.parent
src = (root / "psync-graph/src/effects.rs").read_text()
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

bad = []
for n in sorted(L["REDIS_READS"]):
    c = n.replace("_", "")
    if c in flags and "write" in flags[c]:
        bad.append(f"listed as a read, but Redis flags it write: {n}")
listed = L["REDIS_READS"] | L["REDIS_WRITES"] | L["REDIS_ORDERED"]
for c, f in sorted(flags.items()):
    if "write" not in f or "-" in c or c in listed:
        continue
    if not any(c in L[k] or c.split("_")[0] in L[k] for k in ["WRITE_VERBS", "ORDERED_VERBS"]):
        bad.append(f"Redis flags it write, but psync would guess a read: {c}")
writes = sum("write" in f for f in flags.values())
print(f"{len(flags)} commands, {writes} writes; {len(bad)} problem(s)")
for b in bad:
    print("  " + b)
sys.exit(1 if bad else 0)
