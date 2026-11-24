#!/usr/bin/env bash
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root" || exit 1

for tool in Xvfb dbus-daemon gdbus /usr/libexec/at-spi-bus-launcher /usr/libexec/at-spi2-registryd; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "missing $tool: apt install xvfb dbus libglib2.0-bin at-spi2-core" >&2
    exit 2
  fi
done

. "$root/scripts/x11-build-env.sh"
timeout 900 cargo build -p app --features x11 || exit 1

work="$(mktemp -d)"
pids=()

cleanup() {
  for pid in "${pids[@]}"; do
    kill "$pid" 2>/dev/null
  done
  for pid in "${pids[@]}"; do
    wait "$pid" 2>/dev/null
  done
  rm -rf "$work"
}
trap cleanup EXIT INT TERM

export DISPLAY=:98
Xvfb "$DISPLAY" -screen 0 1280x800x24 >"$work/xvfb.log" 2>&1 &
pids+=("$!")
sleep 1

dbus-daemon --session --nofork --print-address=1 >"$work/bus" 2>"$work/bus.log" &
pids+=("$!")
for _ in $(seq 1 50); do
  [ -s "$work/bus" ] && break
  sleep 0.2
done
DBUS_SESSION_BUS_ADDRESS="$(head -n 1 "$work/bus")"
export DBUS_SESSION_BUS_ADDRESS

/usr/libexec/at-spi-bus-launcher --launch-immediately >"$work/atspi.log" 2>&1 &
pids+=("$!")
sleep 1
/usr/libexec/at-spi2-registryd >>"$work/atspi.log" 2>&1 &
pids+=("$!")
sleep 1
timeout 20 gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus \
  --method org.freedesktop.DBus.Properties.Set org.a11y.Status IsEnabled '<true>' >/dev/null || exit 1

JIRA4MANAGER_CONFIG_DIR="$work/config" "$CARGO_TARGET_DIR/debug/jira4manager" >"$work/app.log" 2>&1 &
pids+=("$!")

timeout 60 python3 -I "$root/scripts/atspi_ids.py" message sign-in-form site-hint token-expiry
