#!/usr/bin/env bash
# Trigger brana-knowledge backup if repo exists. Skip silently otherwise.
# Present but not executable is an error, not a skip (t-6): a lost exec bit
# must not look like "repo not on this machine".

BACKUP_SCRIPT="$HOME/enter_thebrana/brana-knowledge/backup.sh"
[ -e "$BACKUP_SCRIPT" ] || exit 0
if [ ! -x "$BACKUP_SCRIPT" ]; then
    echo "ERROR: $BACKUP_SCRIPT exists but is not executable — run: chmod +x \"$BACKUP_SCRIPT\"" >&2
    exit 1
fi
exec "$BACKUP_SCRIPT"
