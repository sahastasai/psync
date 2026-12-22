#!/usr/bin/env bash
# All.lean must import every verify module; then build it (#835).
set -euo pipefail
cd "$(dirname "$0")"
want=$(ls *.lean | sed 's/\.lean$//' | command grep -vxE 'lakefile|All' | sort)
have=$(sed -n 's/^import //p' All.lean | sort)
[ "$want" = "$have" ] || { echo "All.lean out of date:"; diff <(echo "$want") <(echo "$have"); exit 1; }
"${LAKE:-lake}" build All
