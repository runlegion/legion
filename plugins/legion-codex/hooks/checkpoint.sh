#!/usr/bin/env bash
legion_boot_fetch_checkpoint() {
  local out limit=8 id count

  while :; do
    out=$("$LEGION" recall --repo "$REPO" --domain checkpoint --tier card --limit "$limit" 2>>"$LOG") || return 1
    [[ -n "$out" ]] || break
    id=$(printf '%s\n' "$out" | awk '/^- / && !/^- \[COMPACT CHECKPOINT\]/ && /\(id: [0-9a-f-]+, score:/ {
      sub(/^.*\(id: /,""); sub(/,.*/,""); print; exit
    }')
    if [[ -n "$id" ]]; then
      "$LEGION" recall --repo "$REPO" --id "$id" 2>>"$LOG"
      return
    fi
    count=$(printf '%s\n' "$out" | grep -c '^- ' || true)
    if [[ "$count" == 0 ]]; then
      [[ "$out" != *"[COMPACT CHECKPOINT]"* ]] && printf '%s' "$out"
      return
    fi
    (( count >= limit )) || break
    limit=$((limit * 2))
  done
  "$LEGION" recall --repo "$REPO" --domain snooze --limit 1 2>>"$LOG"
  return
}
