#!/usr/bin/env bash
set -eu

for target in "$@"; do
  for deps in "$target"/*/deps; do
    [ -d "$deps" ] || continue
    seen=""
    while IFS= read -r file; do
      case "$file" in
        *.*) continue ;;
        *-????????????????) ;;
        *) continue ;;
      esac
      path="$deps/$file"
      [ -f "$path" ] && [ -x "$path" ] && [ -f "$path.d" ] || continue
      source=$(head -n 1 "$path.d" | sed 's/^[^:]*: *//; s/ .*//')
      [ -n "$source" ] || continue
      key="${file%-*} $source"
      if printf '%s\n' "$seen" | grep -Fxq "$key"; then
        if [ -n "$(find "$path" -mmin +60)" ]; then
          rm -f "$path" "$path.d"
        fi
      else
        seen="$seen
$key"
      fi
    done < <(ls -1t "$deps")
  done
  for incremental in "$target"/*/incremental; do
    [ -d "$incremental" ] || continue
    seen=""
    while IFS= read -r unit; do
      path="$incremental/$unit"
      case "$unit" in
        *-*) [ -d "$path" ] || continue ;;
        *) continue ;;
      esac
      key="${unit%-*}"
      if printf '%s\n' "$seen" | grep -Fxq "$key"; then
        if [ -n "$(find "$path" -maxdepth 0 -mmin +60)" ]; then
          rm -rf "$path"
        fi
      else
        seen="$seen
$key"
      fi
    done < <(ls -1t "$incremental")
  done
done
