#!/usr/bin/env bash
# Keeps ./target from growing without bound: Cargo never deletes build outputs of older hashes
# (every feature/flag/source change leaves a ~2 GB copy in target/*/build/longrange/<hash>).
# Removes build/ and incremental/ entries untouched for DAYS (default 3), then, while target is
# still over LIMIT_GB (default 40), the oldest ones. Next build only recompiles what was removed.
# Usage: scripts/prune_target.sh [DAYS] [LIMIT_GB]     (run it between builds, not during one)
set -eu
cd "$(dirname "$0")/../target" 2>/dev/null || exit 0
days=${1:-3}; limit=${2:-40}
dirs() { find . -mindepth 3 -maxdepth 4 -type d \( -path '*/build/*/*' -o -path '*/incremental/*' \) 2>/dev/null; }
find . -mindepth 3 -maxdepth 4 -type d \( -path '*/build/*/*' -o -path '*/incremental/*' \) -mtime +"$days" \
  -prune -exec rm -rf {} + 2>/dev/null || true
while [ "$(du -sk . | cut -f1)" -gt $((limit * 1024 * 1024)) ]; do
  old=$(dirs | xargs -r ls -dtr 2>/dev/null | head -20)
  [ -z "$old" ] && break
  echo "$old" | xargs rm -rf
done
du -sh .
