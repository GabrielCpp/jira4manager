#!/usr/bin/env bash
set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root" || exit 1

missing=0
need_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "missing command $1: apt install $2" >&2
    missing=1
  fi
}
need_cmd Xvfb xvfb
need_cmd xdotool xdotool
need_cmd import imagemagick

icd_found=0
for dir in /usr/share/vulkan/icd.d /etc/vulkan/icd.d; do
  if [ -d "$dir" ] && [ -n "$(ls -A "$dir" 2>/dev/null)" ]; then
    icd_found=1
  fi
done
if [ "$icd_found" -eq 0 ]; then
  echo "missing vulkan icd file: apt install mesa-vulkan-drivers" >&2
  missing=1
fi

if ! ldconfig -p 2>/dev/null | grep -q 'libxkbcommon-x11'; then
  echo "missing library libxkbcommon-x11: apt install libxkbcommon-x11-0" >&2
  missing=1
fi

if [ "$missing" -ne 0 ]; then
  exit 2
fi

out="$root/target/headless"
mkdir -p "$out"
rm -f "$out"/*.png "$out/fake.err"
config_dir="$(mktemp -d)"
pids=()

cleanup() {
  for pid in "${pids[@]}"; do
    kill "$pid" 2>/dev/null
  done
  for pid in "${pids[@]}"; do
    wait "$pid" 2>/dev/null
  done
  rm -rf "$config_dir"
}
trap cleanup EXIT INT TERM

shot() {
  timeout 20 import -window root "$out/$1.png"
}

Xvfb :99 -screen 0 1280x800x24 >"$out/xvfb.log" 2>&1 &
pids+=("$!")

for _ in $(seq 1 50); do
  if DISPLAY=:99 timeout 2 xdotool getdisplaygeometry >/dev/null 2>&1; then
    break
  fi
  sleep 0.2
done

cargo xtask fake-jira --port 18788 >"$out/fake.out" 2>"$out/fake.err" &
pids+=("$!")

for _ in $(seq 1 100); do
  if timeout 2 bash -c 'exec 3<>/dev/tcp/127.0.0.1/18788' 2>/dev/null; then
    break
  fi
  sleep 0.3
done

timeout 900 cargo build -p app || exit 1

DISPLAY=:99 JIRA4MANAGER_CONFIG_DIR="$config_dir" cargo run -p app >"$out/app.log" 2>&1 &
pids+=("$!")

window=""
for _ in $(seq 1 100); do
  window="$(DISPLAY=:99 timeout 2 xdotool search --onlyvisible --name . 2>/dev/null | tail -n 1)"
  if [ -n "$window" ]; then
    break
  fi
  sleep 0.3
done
if [ -z "$window" ]; then
  echo "app window did not appear" >&2
  exit 1
fi
sleep 3

export DISPLAY=:99
shot 01-sign-in

timeout 20 xdotool mousemove 640 400 click 1
timeout 20 xdotool type --delay 20 "http://127.0.0.1:18788"
timeout 20 xdotool key Tab
timeout 20 xdotool type --delay 20 "ana.ruiz@acme-labs.test"
timeout 20 xdotool key Tab
timeout 20 xdotool type --delay 20 "fake-jira-token"
timeout 20 xdotool key Return
sleep 4
shot 02-signed-in

timeout 20 xdotool mousemove 400 200 click 1
sleep 2
shot 03-issue-opened

timeout 20 xdotool mousemove 1000 300 click 1
sleep 1
timeout 20 xdotool mousemove 1000 340 click 1
sleep 2
shot 04-status-changed

if grep -q "fake-jira does not serve" "$out/fake.err"; then
  echo "fake-jira reported an unserved route" >&2
  exit 1
fi
exit 0
