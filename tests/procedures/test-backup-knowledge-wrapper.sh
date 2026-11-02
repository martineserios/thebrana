#!/usr/bin/env bash
# Regression test: system/scripts/backup-knowledge.sh must only skip silently
# when brana-knowledge/backup.sh is ABSENT (t-6, relates to t-3291).
#
# The wrapper was `[ -x "$BACKUP_SCRIPT" ] && "$BACKUP_SCRIPT"`. When
# backup.sh existed but had lost its exec bit (brana-knowledge 6c102b37
# committed a 755 -> 644 mode change, 2026-10-05), the test returned 1 and
# the wrapper exited 1 with no output — every /brana:close reported
# "backup-knowledge.sh failed:" with an empty diagnostic, for weeks.
#
# Cases:
#   - backup.sh missing            → exit 0, no output (repo not on this machine)
#   - backup.sh present, not +x    → non-zero, stderr names the path + "not executable"
#   - backup.sh +x, exits 0        → exit 0
#   - backup.sh +x, exits 3        → exit 3, its stderr passes through
#
# HOME is pointed at a temp dir so the wrapper resolves a fake repo.
#
# Run: bash tests/procedures/test-backup-knowledge-wrapper.sh

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WRAPPER="$SCRIPT_DIR/../../system/scripts/backup-knowledge.sh"

PASS=0
FAIL=0

check() {
    local name="$1" cond="$2"
    if [ "$cond" = "1" ]; then
        PASS=$((PASS + 1)); echo "  PASS: $name"
    else
        FAIL=$((FAIL + 1)); echo "  FAIL: $name"
    fi
}

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
REPO="$TMP/enter_thebrana/brana-knowledge"

run_wrapper() {
    OUT=$(HOME="$TMP" bash "$WRAPPER" 2>"$TMP/err"); RC=$?
    ERR=$(cat "$TMP/err")
}

echo "== backup-knowledge.sh wrapper =="

# 1. missing → silent skip
run_wrapper
check "missing: exit 0" "$([ "$RC" -eq 0 ] && echo 1)"
check "missing: no output" "$([ -z "$OUT$ERR" ] && echo 1)"

# 2. present but not executable → loud failure
mkdir -p "$REPO"
printf '#!/usr/bin/env bash\nexit 0\n' > "$REPO/backup.sh"
chmod 644 "$REPO/backup.sh"
run_wrapper
check "not +x: non-zero exit" "$([ "$RC" -ne 0 ] && echo 1)"
check "not +x: stderr says not executable" "$(grep -q 'not executable' <<<"$ERR" && echo 1)"
check "not +x: stderr names the path" "$(grep -qF "$REPO/backup.sh" <<<"$ERR" && echo 1)"

# 3. executable, succeeds
chmod 755 "$REPO/backup.sh"
run_wrapper
check "+x ok: exit 0" "$([ "$RC" -eq 0 ] && echo 1)"

# 4. executable, fails → exit code and diagnostic propagate
printf '#!/usr/bin/env bash\necho "WARNING: integrity check failed" >&2\nexit 3\n' > "$REPO/backup.sh"
run_wrapper
check "+x fail: exit code propagates" "$([ "$RC" -eq 3 ] && echo 1)"
check "+x fail: stderr passes through" "$(grep -q 'integrity check failed' <<<"$ERR" && echo 1)"

echo ""
echo "Results: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
