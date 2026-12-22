#!/usr/bin/env bash
# Inventory of the r6 sync-replay LLBC and its negation-controlled check. Evidence only; no Lean proof.
set -euo pipefail
cd "$(dirname "$0")"
e=../../../docs/evidence/1737/state-20261217
llbc=$e/sync-source/replay_sync1737.llbc
grep -q "$(sha256sum < "$llbc" | cut -d' ' -f1)  replay_sync1737.llbc" $e/charon-sync.sha256
python3 -I -B llbc_inventory.py "$llbc" > $e/llbc-inventory.json
set +e
python3 -I -B -c "import sys; sys.path.insert(0, '.'); import llbc_inventory_check as c; sys.exit(c.main(sys.argv[1]))" "$llbc" | tee $e/llbc-inventory-check.txt
rc=${PIPESTATUS[0]}
set -e
rm -f "$llbc.noloop.tmp"
echo "INVENTORY_CHECK_RC=$rc" | tee -a $e/llbc-inventory-check.txt
exit "$rc"
