#!/usr/bin/env python3
"""Turn tools/check.sh's captured outputs into one JSON summary of present-tense facts.

    summary.py OUT.json STARTED_EPOCH ENDED_EPOCH DIR=LOGFILE=LAKE_RC [...]

Only what this run observed goes in: per project its head commit, lake exit code, each lane
(name, module, axioms, discharges, CONDITIONAL premises, BAD axioms, object: line) and its TCB
line; then the union TCB line, the verdict and the run time. No plans, no estimates.
"""
import json
import re
import subprocess
import sys
from datetime import datetime, timezone

LANE = re.compile(r"^\s*(?P<name>\S+) \((?P<mod>[^)]*)\): axioms \[(?P<axs>[^\]]*)\]"
                  r"(?:\s+CONDITIONAL on \[(?P<cond>[^\]]*)\])?"
                  r"(?:\s+\+ discharges \[(?P<dis>[^\]]*)\])?"
                  r"(?:\s+BAD: \[(?P<bad>[^\]]*)\])?\s*$")
OBJ = re.compile(r"^\s*object: (?P<obj>.*?)(?P<mod>\s+\(from module doc\))?\s*$")
BASE = {"Family.family", "Family.family_inv", "Family.FamilyAbs.family_abs"}


def names(s):
    return [x.strip() for x in (s or "").split(",") if x.strip()]


def head(d):
    try:
        return subprocess.run(["git", "-C", d, "rev-parse", "HEAD"], capture_output=True,
                              text=True, check=True).stdout.strip()
    except (subprocess.CalledProcessError, FileNotFoundError):
        return None


def project(d, log, rc):
    lines = open(log, encoding="utf-8", errors="replace").read().splitlines()
    lanes, base, tcb, errors, missing, bad_dis = [], [], None, [], [], []
    for ln in lines:
        m = LANE.match(ln)
        if m:
            e = {"name": m["name"], "module": m["mod"], "axioms": names(m["axs"]),
                 "discharges": names(m["dis"]), "conditional_on": names(m["cond"]),
                 "bad": names(m["bad"])}
            if m["name"] in BASE:
                base.append(e)
            else:
                e["object"], e["object_source"] = None, None
                lanes.append(e)
            continue
        m = OBJ.match(ln)
        if m and lanes:
            obj = m["obj"]
            lanes[-1]["object"] = None if obj == "UNSTATED" else obj
            lanes[-1]["object_source"] = ("unstated" if obj == "UNSTATED"
                                          else "module doc" if m["mod"] else "docstring")
            continue
        if ln.startswith("TCB:"):
            tcb = ln
        elif "MISSING expected lane:" in ln:
            missing.append(ln.split("MISSING expected lane:")[1].strip())
        elif "BAD discharge" in ln:
            bad_dis.append(ln.strip())
        elif ln.startswith("error:") and "family check:" not in ln:
            errors.append(ln[len("error:"):].strip())
    green = rc == 0 and tcb is not None
    return {"dir": d, "head": head(d), "lake_rc": rc, "green": green, "lanes": lanes,
            "base": base, "tcb": tcb, "missing": missing, "bad_discharges": bad_dis,
            "errors": errors[:20]}


def main():
    out, t0, t1, *specs = sys.argv[1:]
    projects = []
    for s in specs:
        d, log, rc = s.rsplit("=", 2)
        projects.append(project(d, log, int(rc)))
    mods = sorted({m for p in projects if p["tcb"] and p["tcb"].startswith("TCB: ofReduceBool (D135): ")
                   for m in names(p["tcb"].split(": ", 2)[2].strip("[]"))})
    iso = lambda t: datetime.fromtimestamp(int(t), timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    doc = {
        "schema": "family-check/1",
        "started": iso(t0), "finished": iso(t1), "seconds": int(t1) - int(t0),
        "green": all(p["green"] for p in projects),
        "tcb": {"ofReduceBool_D135": mods},
        "projects": projects,
    }
    with open(out, "w", encoding="utf-8") as f:
        json.dump(doc, f, indent=2, ensure_ascii=False)
        f.write("\n")


if __name__ == "__main__":
    main()
