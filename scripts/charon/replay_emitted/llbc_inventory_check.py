"""Checks the #1737 sync-replay LLBC inventory against the recorded facts, then checks that the
same check rejects a copy with the loop removed (negation control). Exit 0 only if both hold."""
import copy
import json
import sys

import llbc_inventory as inv

ENTRY = "replay_sync1737::replay_state"
OPAQUE = {"alloc::vec::Impl::into_iter", "alloc::vec::Impl::push", "alloc::vec::into_iter::Impl::next",
          "core::option::Impl::unwrap", "core::result::Impl::branch", "core::result::Impl::from_residual",
          "core::result::Impl::map_err", "core::slice::iter::Impl::into_iter", "core::slice::iter::Impl::next"}


def ok(out):
    e = out["local"].get(ENTRY, {})
    return (out["charon_version"] == "0.1.341" and not out["has_errors"] and e.get("body") == "Structured"
            and e["loops"] == 1 and e["calls"].get("alloc::vec::Impl::push") == 1
            and out["external"] == dict.fromkeys(sorted(OPAQUE), "Opaque"))


def drop_loops(x):
    if isinstance(x, dict):
        return {k: drop_loops(v) for k, v in x.items() if k != "Loop"}
    return [drop_loops(y) for y in x] if isinstance(x, list) else x


def main(llbc):
    real = inv.inventory(llbc)
    d = json.load(open(llbc))
    d["translated"]["fun_decls"] = drop_loops(d["translated"]["fun_decls"])
    mutant_path = llbc + ".noloop.tmp"
    json.dump(d, open(mutant_path, "w"))
    mutant = inv.inventory(mutant_path)
    print(f"REAL_OK={ok(real)} NOLOOP_REJECTED={not ok(mutant)}")
    return 0 if ok(real) and not ok(mutant) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))
