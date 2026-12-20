#!/usr/bin/env bash
# Runtime regression only; no Prusti or Lean acceptance is inferred.
set -euo pipefail
repo=$(git rev-parse --show-toplevel)
cd "$repo"
evidence="$repo/docs/evidence/1737/prusti-receiver-20261220"
scratch=$(mktemp -d)
probe="$repo/scripts/charon/replay_emitted/prusti-receiver"
python3 - "$probe" "$scratch" "$evidence" <<'PYCODE'
from pathlib import Path
import sys
probe, scratch, evidence = map(Path, sys.argv[1:])
source=(probe/'src/lib.rs').read_text()
assert source.count('self.value += 1;') == 2
mutant=source.replace('self.value += 1;', '/* mutant: increment omitted */')
(scratch/'src').mkdir()
(scratch/'src/lib.rs').write_text(mutant)
(evidence/'no-increment.rs').write_text(mutant)
for name in ['Cargo.toml','Cargo.lock']:
    (scratch/name).write_bytes((probe/name).read_bytes())
PYCODE
set +e
cargo test --offline --locked --manifest-path "$scratch/Cargo.toml" --features trait-probe,match-probe,quantifier-probe > "$evidence/no-increment.log" 2>&1
mutant_rc=$?
set -e
python3 - "$mutant_rc" "$evidence/no-increment.log" <<'PYCODE'
from pathlib import Path
import sys
log=Path(sys.argv[2]).read_text()
assert int(sys.argv[1]) == 101, log
assert 'test result: FAILED. 0 passed; 4 failed;' in log, log
assert "could not compile" not in log, log
for name in ['inherent','trait','match','quantifier']:
    assert f'tests::{name}_witnesses ... FAILED' in log, log
print('RUNTIME_MUTANT_REJECTED four assertion failures; not a Prusti negation')
PYCODE
cargo test --offline --locked --manifest-path scripts/charon/replay_emitted/Cargo.toml --test state --test never > "$evidence/replay-regression.log" 2>&1
rustc --edition 2024 scripts/charon/replay_emitted/sync_probe_check.rs -o "$scratch/sync-check"
"$scratch/sync-check" "$repo" "$scratch/compat" > "$evidence/source-compatibility.log" 2>&1
python3 - "$evidence" <<'PYCODE'
from pathlib import Path
import sys,json,hashlib
root=Path(sys.argv[1]); rows={}
for name in ['no-increment.log','replay-regression.log','source-compatibility.log']:
    p=root/name; raw=p.read_bytes(); archived=raw.rstrip(b'\n')+b'\n'
    rows[name]={'raw_sha256':hashlib.sha256(raw).hexdigest(),
                'archive_sha256':hashlib.sha256(archived).hexdigest(),
                'removed_terminal_newlines':len(raw)-len(archived)}
    p.write_bytes(archived)
(root/'regression-normalization.json').write_text(json.dumps(rows,indent=2)+'\n')
PYCODE
rustfmt --edition 2021 --check scripts/charon/replay_emitted/prusti-receiver/src/lib.rs
git diff --check
printf 'RECEIVER_RUNTIME_REGRESSION_PASS; formal gates unavailable/missing\n'
