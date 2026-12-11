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
if command -v xdotool >/dev/null 2>&1; then
  xdo=(xdotool)
elif command -v python3 >/dev/null 2>&1 && python3 -c 'import ctypes.util, sys; sys.exit(0 if ctypes.util.find_library("Xtst") and ctypes.util.find_library("X11") else 1)'; then
  xdo=(python3 "$root/scripts/xdo.py")
else
  echo "missing xdotool and the python3 fallback: apt install xdotool, or python3 with libXtst6 and libX11-6" >&2
  missing=1
fi
need_cmd python3 python3
need_cmd import imagemagick
need_cmd xwininfo x11-utils
need_cmd dbus-daemon dbus
need_cmd gdbus libglib2.0-bin
need_cmd gnome-keyring-daemon gnome-keyring
need_cmd /usr/libexec/at-spi-bus-launcher at-spi2-core
need_cmd /usr/libexec/at-spi2-registryd at-spi2-core
if ! python3 -I -c 'import gi; gi.require_version("Atspi", "2.0")' >/dev/null 2>&1; then
  echo "missing the python Atspi binding: apt install python3-gi gir1.2-atspi-2.0" >&2
  missing=1
fi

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
rm -f "$out"/*.png "$out/fake.err" "$out/opened.txt"
config_dir="$(mktemp -d)"
bin_dir="$(mktemp -d)"
bus_dir="$(mktemp -d)"
pids=()

cleanup() {
  for pid in "${pids[@]}"; do
    kill "$pid" 2>/dev/null
  done
  for pid in "${pids[@]}"; do
    wait "$pid" 2>/dev/null
  done
  rm -rf "$config_dir" "$bin_dir" "$bus_dir"
}
trap cleanup EXIT INT TERM

shot() {
  timeout 20 import -window root "$out/$1.png"
}

shows() {
  timeout 60 python3 -I "$root/scripts/atspi_ids.py" "$@" || exit 1
}

click_id() {
  local at x y
  at="$(shows --bounds "$1")" || exit 1
  read -r x y <<<"$at"
  timeout 20 "${xdo[@]}" mousemove "$x" "$y" click 1
}

default_fake_args="--scenario epic=CASE --scenario create-people --scenario description-panel-table-image=CASE-3 --scenario board-rank --scenario multi-mix"
J4M_FAKE_ARGS="${J4M_FAKE_ARGS-$default_fake_args}"

. "$root/scripts/x11-build-env.sh"
. "$root/scripts/atspi-bus.sh"

Xvfb :99 -screen 0 1280x800x24 >"$out/xvfb.log" 2>&1 &
pids+=("$!")

for _ in $(seq 1 50); do
  if DISPLAY=:99 timeout 2 "${xdo[@]}" getdisplaygeometry >/dev/null 2>&1; then
    break
  fi
  sleep 0.2
done

DISPLAY=:99 start_atspi_bus "$bus_dir"

mkdir -m 700 "$bus_dir/home" "$bus_dir/run"
printf 'smoke' | HOME="$bus_dir/home" XDG_DATA_HOME="$bus_dir/home/data" XDG_RUNTIME_DIR="$bus_dir/run" \
  gnome-keyring-daemon --foreground --unlock --components=secrets >"$out/keyring.log" 2>&1 &
pids+=("$!")
secrets=""
for _ in $(seq 1 50); do
  secrets="$(timeout 5 gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
    --method org.freedesktop.DBus.NameHasOwner org.freedesktop.secrets)"
  if [ "$secrets" = "(true,)" ]; then
    break
  fi
  sleep 0.2
done
if [ "$secrets" != "(true,)" ]; then
  echo "the smoke keyring did not start, see $out/keyring.log" >&2
  exit 1
fi

timeout 2400 cargo build -p xtask || exit 1

cargo xtask fake-jira --port 18788 ${J4M_FAKE_ARGS:-} >"$out/fake.out" 2>"$out/fake.err" &
pids+=("$!")

for _ in $(seq 1 100); do
  if timeout 2 bash -c 'exec 3<>/dev/tcp/127.0.0.1/18788' 2>/dev/null; then
    break
  fi
  sleep 0.3
done

if [ "$J4M_FAKE_ARGS" = "$default_fake_args" ]; then
  seeded="$(curl -s -u ana.ruiz@acme-labs.test:fake-jira-token -H 'Content-Type: application/json' \
    -d '{"fields":{"project":{"key":"CASE"},"issuetype":{"name":"Bug"},"summary":"Smoke root cause walk","customfield_10005":{"value":"S2 Major"},"customfield_10007":{"value":"Backend","child":{"value":"Database"}},"environment":{"type":"doc","version":1,"content":[{"type":"paragraph","content":[{"type":"text","text":"Staging"}]}]}}}' \
    "http://127.0.0.1:18788/rest/api/3/issue")"
  if ! printf '%s' "$seeded" | grep -q '"key":"CASE-10"'; then
    echo "the fake did not create the properties bug: $seeded" >&2
    exit 1
  fi
fi

printf '#!/bin/sh\necho "$1" >> "%s/opened.txt"\n' "$out" >"$bin_dir/xdg-open"
chmod +x "$bin_dir/xdg-open"

timeout 2400 cargo build -p app --features x11 || exit 1

PATH="$bin_dir:$PATH" DISPLAY=:99 JIRA4MANAGER_CONFIG_DIR="$config_dir" cargo run -p app --features x11 >"$out/app.log" 2>&1 &
pids+=("$!")

window=""
for _ in $(seq 1 100); do
  window="$(DISPLAY=:99 timeout 2 xwininfo -root -tree 2>/dev/null | grep -E ' [0-9]{3,}x[0-9]{3,}\+' | head -n 1)"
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

shows site
click_id site
timeout 20 "${xdo[@]}" type --delay 20 "http://127.0.0.1:18788"
timeout 20 "${xdo[@]}" key Tab
timeout 20 "${xdo[@]}" type --delay 20 "ana.ruiz@acme-labs.test"
timeout 20 "${xdo[@]}" key Tab
timeout 20 "${xdo[@]}" type --delay 20 "fake-jira-token"
timeout 20 "${xdo[@]}" key Return
sleep 4
shot 02-signed-in

if [ -n "${J4M_SCROLL:-}" ]; then
  timeout 60 "${xdo[@]}" mousemove 700 400 mousemove 701 401 scroll down "$J4M_SCROLL"
  sleep 2
  shot 02b-scrolled
fi

timeout 20 "${xdo[@]}" key j key j
sleep 1
shot 02c-highlight

timeout 20 "${xdo[@]}" key Return
sleep 3
shot 02d-pane

timeout 20 "${xdo[@]}" key Escape
sleep 1
shot 02e-pane-closed

timeout 20 "${xdo[@]}" mousemove 409 110 click 1
sleep 1
shot 02f-filter-bug

timeout 20 "${xdo[@]}" key slash
timeout 20 "${xdo[@]}" type --delay 20 "attach"
sleep 1
shot 02g-filter-text

timeout 20 "${xdo[@]}" key Escape
for _ in 1 2 3; do
  timeout 20 "${xdo[@]}" key Tab
done
sleep 1
shot 02h-filter-tooltip

timeout 20 "${xdo[@]}" type --delay 20 "zzz"
timeout 20 "${xdo[@]}" key slash
timeout 20 "${xdo[@]}" type --delay 20 "zzz"
sleep 1
shot 02i-filter-no-match

timeout 20 "${xdo[@]}" mousemove 1222 110 click 1
sleep 1
shot 02j-filters-cleared

if [ "$J4M_FAKE_ARGS" = "$default_fake_args" ]; then
  timeout 20 "${xdo[@]}" key slash
  timeout 20 "${xdo[@]}" type --delay 20 "Smoke root cause"
  sleep 1
  timeout 20 "${xdo[@]}" key Escape
  timeout 20 "${xdo[@]}" key j
  sleep 1
  timeout 20 "${xdo[@]}" key Return
  sleep 3
  shot 02k-properties

  timeout 20 "${xdo[@]}" mousemove 1150 357 click 1
  sleep 1
  shot 02l-empty-revealed

  timeout 20 "${xdo[@]}" mousemove 1170 325 click 1
  sleep 2
  shot 02m-lock-opened
  opened="$(cat "$out/opened.txt" 2>/dev/null)"
  if [ "$opened" != "http://127.0.0.1:18788/browse/CASE-10" ]; then
    echo "the Root cause lock opened '$opened'" >&2
    exit 1
  fi

  timeout 20 "${xdo[@]}" mousemove 823 83 click 1
  sleep 1
  shot 02n-title-open
  timeout 20 "${xdo[@]}" type --delay 20 " retitled"
  timeout 20 "${xdo[@]}" key Return
  retitled=""
  for _ in $(seq 1 50); do
    retitled="$(curl -s -m 5 -u ana.ruiz@acme-labs.test:fake-jira-token "http://127.0.0.1:18788/rest/api/3/issue/CASE-10?fields=summary")"
    if printf '%s' "$retitled" | grep -q '"summary":"Smoke root cause walk retitled"'; then
      break
    fi
    sleep 0.2
  done
  sleep 1
  shot 02o-title-saved
  if ! printf '%s' "$retitled" | grep -q '"summary":"Smoke root cause walk retitled"'; then
    echo "the fake does not hold the new title of CASE-10: $retitled" >&2
    exit 1
  fi

  timeout 20 "${xdo[@]}" key p
  sleep 1
  shot 02o1-priority-open
  timeout 20 "${xdo[@]}" key Up Up Return
  prioritised=""
  for _ in $(seq 1 50); do
    prioritised="$(curl -s -m 5 -u ana.ruiz@acme-labs.test:fake-jira-token "http://127.0.0.1:18788/rest/api/3/issue/CASE-10?fields=priority")"
    if printf '%s' "$prioritised" | grep -q '"name":"Highest"'; then
      break
    fi
    sleep 0.2
  done
  sleep 1
  shot 02o2-priority-saved
  if ! printf '%s' "$prioritised" | grep -q '"name":"Highest"'; then
    echo "the fake does not hold the new priority of CASE-10: $prioritised" >&2
    exit 1
  fi

  sprint_at="$(timeout 60 python3 -I "$root/scripts/atspi_ids.py" --bounds prop-customfield_10000-value)" || exit 1
  read -r sprint_x sprint_y <<<"$sprint_at"
  timeout 20 "${xdo[@]}" mousemove "$sprint_x" "$sprint_y" click 1
  sleep 2
  shot 02o3-sprint-open
  timeout 20 "${xdo[@]}" key Down Return
  sprinted=""
  for _ in $(seq 1 50); do
    sprinted="$(curl -s -m 5 -u ana.ruiz@acme-labs.test:fake-jira-token "http://127.0.0.1:18788/rest/api/3/issue/CASE-10?fields=customfield_10000")"
    if printf '%s' "$sprinted" | grep -q '"name":"Sprint 15"'; then
      break
    fi
    sleep 0.2
  done
  sleep 1
  shot 02o4-sprint-moved
  if ! printf '%s' "$sprinted" | grep -q '"name":"Sprint 15"'; then
    echo "the fake does not hold CASE-10 in Sprint 15: $sprinted" >&2
    exit 1
  fi

  parented="$(curl -s -m 5 -o /dev/null -w '%{http_code}' -u ana.ruiz@acme-labs.test:fake-jira-token \
    -X PUT -H 'Content-Type: application/json' -d '{"fields":{"parent":{"key":"CASE-9"}}}' \
    "http://127.0.0.1:18788/rest/api/3/issue/CASE-2")"
  if [ "$parented" != "204" ]; then
    echo "the fake did not put CASE-2 under CASE-9: $parented" >&2
    exit 1
  fi

  timeout 60 python3 -I "$root/scripts/atspi_ids.py" --gone message-dismiss || exit 1
  epics_at="$(timeout 60 python3 -I "$root/scripts/atspi_ids.py" --bounds project-CASE-epics)" || exit 1
  read -r epics_x epics_y <<<"$epics_at"
  timeout 20 "${xdo[@]}" mousemove "$epics_x" "$epics_y" click 1
  timeout 60 python3 -I "$root/scripts/atspi_ids.py" epic-CASE-9 || exit 1
  sleep 2
  shot 02o5-epics
  epic_at="$(timeout 60 python3 -I "$root/scripts/atspi_ids.py" --bounds epic-CASE-9)" || exit 1
  read -r epic_x epic_y <<<"$epic_at"
  timeout 20 "${xdo[@]}" mousemove "$epic_x" "$epic_y" click 1
  timeout 60 python3 -I "$root/scripts/atspi_ids.py" epic-pane pane-title epic-child-CASE-2 || exit 1
  sleep 2
  shot 02o6-epic-pane
  header_at="$(timeout 60 python3 -I "$root/scripts/atspi_ids.py" --bounds epic-pane-header)" || exit 1
  read -r header_x header_y <<<"$header_at"
  timeout 20 "${xdo[@]}" mousemove "$header_x" "$header_y" click 1
  sleep 1
  timeout 20 "${xdo[@]}" key Tab Tab Tab Tab Return
  timeout 60 python3 -I "$root/scripts/atspi_ids.py" pane-title-field || exit 1
  timeout 20 "${xdo[@]}" key ctrl+a
  timeout 20 "${xdo[@]}" type --delay 20 "Smoke epic retitled"
  timeout 20 "${xdo[@]}" key Return
  renamed=""
  for _ in $(seq 1 50); do
    renamed="$(curl -s -m 5 -u ana.ruiz@acme-labs.test:fake-jira-token "http://127.0.0.1:18788/rest/api/3/issue/CASE-9?fields=summary")"
    if printf '%s' "$renamed" | grep -q '"summary":"Smoke epic retitled"'; then
      break
    fi
    sleep 0.2
  done
  sleep 1
  shot 02o9-epic-edit
  if ! printf '%s' "$renamed" | grep -q '"summary":"Smoke epic retitled"'; then
    echo "the fake does not hold the new title of CASE-9: $renamed" >&2
    exit 1
  fi
  timeout 20 "${xdo[@]}" key Escape
  sleep 1

  click_id project-CASE1
  click_id project-CASE1-board
  shows board-line card-CASE1-1 card-CASE1-2 card-CASE1-3
  board_line="$(shows --name board-line)" || exit 1
  if [ "$board_line" != "Jira board CASE1 board · Kanban" ]; then
    echo "the board line reads: $board_line" >&2
    exit 1
  fi
  above=0
  for card in card-CASE1-1 card-CASE1-2 card-CASE1-3; do
    card_at="$(shows --bounds "$card")" || exit 1
    read -r _ card_y <<<"$card_at"
    if [ "$card_y" -le "$above" ]; then
      echo "$card is not below the card ranked before it" >&2
      exit 1
    fi
    above="$card_y"
  done
  sleep 2
  shot 02o6b-board
  waiting="$(curl -s -m 5 -u ana.ruiz@acme-labs.test:fake-jira-token -H 'Content-Type: application/json' \
    -d '{"fields":{"project":{"key":"CASE1"},"issuetype":{"name":"Task"},"summary":"Smoke waiting in the backlog"}}' \
    "http://127.0.0.1:18788/rest/api/3/issue")"
  waiting_key="$(printf '%s' "$waiting" | grep -o '"key":"CASE1-[0-9]*"' | cut -d'"' -f4)"
  if [ -z "$waiting_key" ]; then
    echo "the fake did not create the backlog task: $waiting" >&2
    exit 1
  fi
  click_id board-tab-backlog
  shows backlog-kanban-line "backlog-row-$waiting_key"
  kanban_line="$(shows --name backlog-kanban-line)" || exit 1
  case "$kanban_line" in
  [0-9]*" in the Backlog status, in the order Jira ranks them.") ;;
  *)
    echo "the kanban backlog line reads: $kanban_line" >&2
    exit 1
    ;;
  esac
  sleep 2
  shot 02o6g-kanban-backlog
  click_id board-tab-board
  shows board-column-0-header card-CASE1-1
  joined="$(curl -s -m 5 -o /dev/null -w '%{http_code}' -u ana.ruiz@acme-labs.test:fake-jira-token \
    -H 'Content-Type: application/json' -d '{"issues":["CASE-1"]}' \
    "http://127.0.0.1:18788/rest/agile/1.0/sprint/14/issue")"
  if [ "$joined" != "204" ]; then
    echo "the fake did not move CASE-1 into Sprint 14: $joined" >&2
    exit 1
  fi
  click_id project-CASE
  click_id project-CASE-board
  shows card-CASE-1
  shows --gone card-CASE-10
  scrum_line="$(shows --name board-line)" || exit 1
  case "$scrum_line" in
  "Jira board CASE board · Scrum · Sprint 14, ends Nov 30"*) ;;
  *)
    echo "the scrum board line reads: $scrum_line" >&2
    exit 1
    ;;
  esac
  sleep 2
  shot 02o6c-scrum-board
  click_id board-tab-backlog
  shows backlog-sprint-14 backlog-row-CASE-1 backlog-note
  backlog_tab="$(shows --name board-tab-backlog)" || exit 1
  case "$backlog_tab" in
  "Backlog, "[0-9]*) ;;
  *)
    echo "the backlog tab reads: $backlog_tab" >&2
    exit 1
    ;;
  esac
  sleep 2
  shot 02o6f-scrum-backlog
  click_id board-tab-board
  shows board-column-0-header card-CASE-1

  click_id project-MULTI
  click_id project-MULTI-board
  shows card-MULTI-3
  click_id board-picker
  shows board-picker-list board-option-5
  timeout 20 "${xdo[@]}" key Escape
  shows --gone board-picker-list
  timeout 20 "${xdo[@]}" key Return
  shows board-picker-list board-option-5
  timeout 20 "${xdo[@]}" key Down
  sleep 2
  shot 02o6d-board-picker
  timeout 20 "${xdo[@]}" key Return
  shows --gone board-picker-list
  shows board-column-0-header card-MULTI-5
  switched="$(shows --name board-column-0-header)" || exit 1
  if [ "$switched" != "Selected" ]; then
    echo "the first column of the chosen board reads: $switched" >&2
    exit 1
  fi
  picked="$(shows --name board-picker)" || exit 1
  if [ "$picked" != "Jira board MULTI flow · Kanban. Choose a board" ]; then
    echo "the board picker reads: $picked" >&2
    exit 1
  fi
  sleep 2
  shot 02o6e-board-switched

  click_id project-CASE
  issues_at="$(timeout 60 python3 -I "$root/scripts/atspi_ids.py" --bounds project-CASE-issues)" || exit 1
  read -r issues_x issues_y <<<"$issues_at"
  timeout 20 "${xdo[@]}" mousemove "$issues_x" "$issues_y" click 1
  sleep 3
  shot 02o7-issues-again

  timeout 20 "${xdo[@]}" key Escape
  sleep 1
  timeout 20 "${xdo[@]}" key slash
  timeout 20 "${xdo[@]}" key ctrl+a
  timeout 20 "${xdo[@]}" type --delay 20 "CASE-3"
  sleep 1
  timeout 20 "${xdo[@]}" key Escape
  timeout 20 "${xdo[@]}" key j
  sleep 1
  timeout 20 "${xdo[@]}" key Return
  sleep 3
  shot 02p-locked-description
  timeout 60 python3 -I "$root/scripts/atspi_ids.py" description-placeholder-0 description-placeholder-1 \
    description-placeholder-2 description-lock --no-button "Edit Description" || exit 1

  timeout 20 "${xdo[@]}" key Escape
  sleep 1
  timeout 20 "${xdo[@]}" key slash
  timeout 20 "${xdo[@]}" key ctrl+a
  timeout 20 "${xdo[@]}" type --delay 20 "CASE-1"
  sleep 1
  timeout 20 "${xdo[@]}" key Escape
  sleep 1
  first_at="$(timeout 60 python3 -I "$root/scripts/atspi_ids.py" --bounds issue-CASE-1)" || exit 1
  read -r first_x first_y <<<"$first_at"
  timeout 20 "${xdo[@]}" mousemove "$first_x" "$first_y" click 1
  sleep 3
  shot 02q-comments
  shows comments-header comments-list comment-row-1 comment-row-3 comment-edited-1 \
    comments-add-in-browser
  edit_at="$(timeout 60 python3 -I "$root/scripts/atspi_ids.py" --bounds description-edit)" || exit 1
  read -r edit_x edit_y <<<"$edit_at"
  timeout 20 "${xdo[@]}" mousemove "$edit_x" "$edit_y" click 1
  sleep 1
  shot 02q-editor-open
  timeout 20 "${xdo[@]}" key ctrl+a
  timeout 20 "${xdo[@]}" type --delay 20 "# Walk heading"
  timeout 20 "${xdo[@]}" key Return
  timeout 20 "${xdo[@]}" type --delay 20 -- "- one"
  timeout 20 "${xdo[@]}" key Return
  timeout 20 "${xdo[@]}" type --delay 20 "**bold**"
  timeout 20 "${xdo[@]}" key ctrl+Return
  described=""
  for _ in $(seq 1 50); do
    described="$(curl -s -m 5 -u ana.ruiz@acme-labs.test:fake-jira-token "http://127.0.0.1:18788/rest/api/3/issue/CASE-1?fields=description")"
    if printf '%s' "$described" | grep -q '"type":"heading"'; then
      break
    fi
    sleep 0.2
  done
  sleep 1
  shot 02r-description-saved
  if ! printf '%s' "$described" | grep -q '"type":"heading"'; then
    echo "the fake does not hold the new description of CASE-1: $described" >&2
    exit 1
  fi

  timeout 20 "${xdo[@]}" key Escape
  sleep 1
  timeout 20 "${xdo[@]}" key slash
  timeout 20 "${xdo[@]}" key ctrl+a
  timeout 20 "${xdo[@]}" key BackSpace
  timeout 20 "${xdo[@]}" key Escape
  sleep 1
fi

timeout 20 "${xdo[@]}" mousemove 316 110 click 1
sleep 1
timeout 20 "${xdo[@]}" mousemove 330 152 click 1
sleep 1
shot 03-group-collapsed

timeout 20 "${xdo[@]}" mousemove 320 70 click 1
sleep 3
shot 04-show-done

timeout 20 "${xdo[@]}" mousemove 852 110 click 1
sleep 1
shot 05-priority-open

timeout 20 "${xdo[@]}" mousemove 880 186 click 1
sleep 1
shot 06-priority-high-ticked

timeout 20 "${xdo[@]}" mousemove 1049 488 click 1
sleep 1
shot 07-row-label-ticks

timeout 20 "${xdo[@]}" key Escape
sleep 1
timeout 20 "${xdo[@]}" mousemove 961 110 click 1
sleep 1
shot 07a-priority-filter-cleared
timeout 20 "${xdo[@]}" key c
sleep 3
shot 08-create-dialog

timeout 20 "${xdo[@]}" key shift+Tab key Return
sleep 2
shot 08a-create-fields

timeout 20 "${xdo[@]}" key Right
sleep 3
shot 08a-create-arrow-type

timeout 20 "${xdo[@]}" key Right
sleep 3
shot 08a-create-arrow-story

timeout 20 "${xdo[@]}" mousemove 640 204 click 1
timeout 20 "${xdo[@]}" type --delay 20 "Smoke created issue"
sleep 1
shot 08b-create-typed

timeout 20 "${xdo[@]}" key Tab key Tab key Tab key Return
shows create-list-options create-list-option-3
shot 08d-priority-list
timeout 20 "${xdo[@]}" type --delay 20 "High"
shows --gone create-list-option-3
timeout 20 "${xdo[@]}" key Down key Return
shows --gone create-list-options
shot 08e-priority-chosen
timeout 20 "${xdo[@]}" key Tab key Return
shows create-list-option-acc-omar
shot 08e1-assignee-list
timeout 20 "${xdo[@]}" type --delay 20 "Ana"
shows --gone create-list-option-acc-omar
shows create-list-option-5b10ac8d82e05b22cc7d4ef5
timeout 20 "${xdo[@]}" key Return
shows --gone create-list-options
timeout 20 "${xdo[@]}" key Tab key Return
shows create-list-search
timeout 20 "${xdo[@]}" type --delay 20 "Dana"
shows create-list-option-acc-dana-1
shot 08e2-reviewer-two-danas
timeout 20 "${xdo[@]}" key Return
shows --gone create-list-options
timeout 20 "${xdo[@]}" key Tab key Tab key Tab
timeout 20 "${xdo[@]}" type --delay 20 "8"
timeout 20 "${xdo[@]}" key Tab key Return
shows create-list-options
timeout 20 "${xdo[@]}" key Down key Return
shows --gone create-list-options
timeout 20 "${xdo[@]}" key Tab key Return
shows create-list-options
timeout 20 "${xdo[@]}" key Down key Down
shot 08e3-sprint-list
timeout 20 "${xdo[@]}" key Return
shows --gone create-list-options
shot 08e4-sprint-footer
timeout 20 "${xdo[@]}" key Tab key Return
shows create-list-search
timeout 20 "${xdo[@]}" type --delay 20 "j4m-smoke-new"
shows "create-list-option- new label"
timeout 20 "${xdo[@]}" key Return
shot 08e5-label-ticked
timeout 20 "${xdo[@]}" key Escape
shows --gone create-list-search
timeout 20 "${xdo[@]}" key Tab key Return
shows create-list-options
timeout 20 "${xdo[@]}" key Down key Down key Return
timeout 20 "${xdo[@]}" key Escape
shows --gone create-list-options
timeout 20 "${xdo[@]}" key Tab key Return
shows create-list-options
timeout 20 "${xdo[@]}" key Return
timeout 20 "${xdo[@]}" key Escape
shows --gone create-list-options
timeout 20 "${xdo[@]}" key Tab
timeout 20 "${xdo[@]}" type --delay 20 "2026-12-01"
sleep 1
shot 08f-fields-filled

timeout 20 "${xdo[@]}" key ctrl+Return
shows --gone create-dialog
sleep 1
shot 08c-created

if [ "$J4M_FAKE_ARGS" = "$default_fake_args" ]; then
  fields="summary,priority,duedate,assignee,labels,components,fixVersions,parent,customfield_10000,customfield_10001,customfield_10002"
  created="$(curl -s -u ana.ruiz@acme-labs.test:fake-jira-token "http://127.0.0.1:18788/rest/api/3/issue/CASE-11?fields=$fields")"
  if ! printf '%s' "$created" | python3 -I -c '
import json, sys

fields = json.load(sys.stdin)["fields"]
names = lambda items: [item["name"] for item in items]
expected = {
    "summary": fields["summary"] == "Smoke created issue",
    "priority": fields["priority"]["name"] == "High",
    "duedate": fields["duedate"] == "2026-12-01",
    "story points": fields["customfield_10001"] == 8,
    "assignee": (fields["assignee"] or {}).get("displayName") == "Ana Ruiz",
    "reviewer": (fields["customfield_10002"] or {}).get("displayName") == "Dana Lee",
    "labels": "j4m-smoke-new" in fields["labels"],
    "component": "Intake" in names(fields["components"]),
    "fix version": "2026.12" in names(fields["fixVersions"]),
    "parent": (fields["parent"] or {}).get("key") == "CASE-9",
    "sprint": "Sprint 15" in names(fields["customfield_10000"] or []),
}
missing = [name for name, held in expected.items() if not held]
if missing:
    sys.exit("the smoke issue lacks " + ", ".join(missing))
'; then
    echo "the smoke issue read back wrong: $created" >&2
    exit 1
  fi

  timeout 20 "${xdo[@]}" key Escape
  sleep 1
  timeout 20 "${xdo[@]}" key slash
  timeout 20 "${xdo[@]}" key ctrl+a
  timeout 20 "${xdo[@]}" type --delay 20 "CASE-11"
  sleep 1
  timeout 20 "${xdo[@]}" key Escape
  click_id issue-CASE-11-epic
  shows epic-pane-header epic-child-CASE-11
  sleep 1
  shot 09a-chip-to-epic
  click_id epic-child-CASE-11
  shows pane-header pane-epic prop-priority
  sleep 1
  shot 09b-child-from-epic
  click_id pane-epic
  shows epic-pane-header epic-child-CASE-11
  sleep 1
  shot 09c-back-on-epic
  timeout 20 "${xdo[@]}" key Escape
  shows --gone epic-pane

  click_id project-CASE-epics
  shows epics-new-epic epic-CASE-9
  timeout 20 "${xdo[@]}" key c
  shows create-dialog create-fields
  timeout 20 "${xdo[@]}" key ctrl+Return
  shows create-error
  sleep 1
  shot 02o7r-new-epic-required
  timeout 20 "${xdo[@]}" type --delay 20 "Smoke epic"
  sleep 1
  shot 02o7a-new-epic-dialog
  timeout 20 "${xdo[@]}" key ctrl+Return
  shows --gone create-dialog
  shows epic-CASE-12 message-open
  sleep 1
  shot 02o7-new-epic
  made="$(curl -s -m 5 -u ana.ruiz@acme-labs.test:fake-jira-token "http://127.0.0.1:18788/rest/api/3/issue/CASE-12?fields=summary,issuetype")"
  extra="$(curl -s -m 5 -o /dev/null -w '%{http_code}' -u ana.ruiz@acme-labs.test:fake-jira-token \
    "http://127.0.0.1:18788/rest/api/3/issue/CASE-13?fields=summary")"
  if ! printf '%s' "$made" | grep -q '"summary":"Smoke epic"' ||
    ! printf '%s' "$made" | grep -q '"name":"Epic"' || [ "$extra" != "404" ]; then
    echo "the fake does not hold one new epic: $made, CASE-13 answered $extra" >&2
    exit 1
  fi

  click_id epic-CASE-9
  shows epic-pane-header epic-new-child
  click_id epic-new-child
  shows create-dialog create-fields create-field-parent-value
  sleep 1
  timeout 20 "${xdo[@]}" key shift+Tab key Return
  sleep 2
  click_id create-summary
  timeout 20 "${xdo[@]}" type --delay 20 "Smoke child"
  sleep 1
  shot 02o8a-new-child-dialog
  timeout 20 "${xdo[@]}" key ctrl+Return
  shows --gone create-dialog
  shows epic-child-CASE-13 message-open
  sleep 1
  shot 02o8-new-child
  child="$(curl -s -m 5 -u ana.ruiz@acme-labs.test:fake-jira-token "http://127.0.0.1:18788/rest/api/3/issue/CASE-13?fields=summary,parent")"
  extra="$(curl -s -m 5 -o /dev/null -w '%{http_code}' -u ana.ruiz@acme-labs.test:fake-jira-token \
    "http://127.0.0.1:18788/rest/api/3/issue/CASE-14?fields=summary")"
  if ! printf '%s' "$child" | python3 -I -c '
import json, sys

fields = json.load(sys.stdin)["fields"]
if fields["summary"] != "Smoke child" or (fields["parent"] or {}).get("key") != "CASE-9":
    sys.exit(1)
' || [ "$extra" != "404" ]; then
    echo "the fake does not hold one new child of CASE-9: $child, CASE-14 answered $extra" >&2
    exit 1
  fi

  loose="$(curl -s -m 5 -u ana.ruiz@acme-labs.test:fake-jira-token -H 'Content-Type: application/json' \
    -d '{"fields":{"project":{"key":"CASE"},"issuetype":{"name":"Task"},"summary":"Smoke loose task"}}' \
    "http://127.0.0.1:18788/rest/api/3/issue")"
  if ! printf '%s' "$loose" | grep -q '"key":"CASE-14"'; then
    echo "the fake did not create the loose task: $loose" >&2
    exit 1
  fi
  click_id epic-add-existing
  shows epic-add-existing-search epic-add-existing-option-CASE-14
  timeout 20 "${xdo[@]}" type --delay 20 "ASE-14"
  shows epic-add-existing-option-CASE-14
  sleep 1
  shot 02o9a-add-existing-picker
  timeout 20 "${xdo[@]}" key Return
  shows --gone epic-add-existing-search
  shows epic-child-CASE-14
  attached=""
  for _ in $(seq 1 50); do
    attached="$(curl -s -m 5 -u ana.ruiz@acme-labs.test:fake-jira-token "http://127.0.0.1:18788/rest/api/3/issue/CASE-14?fields=parent")"
    if printf '%s' "$attached" | grep -q '"key":"CASE-9"'; then
      break
    fi
    sleep 0.2
  done
  sleep 1
  shot 02o9-add-existing
  if ! printf '%s' "$attached" | grep -q '"key":"CASE-9"'; then
    echo "the fake does not hold CASE-14 under CASE-9: $attached" >&2
    exit 1
  fi

  click_id epic-child-CASE-14-remove
  shows --gone epic-child-CASE-14
  removed=""
  for _ in $(seq 1 50); do
    removed="$(curl -s -m 5 -u ana.ruiz@acme-labs.test:fake-jira-token "http://127.0.0.1:18788/rest/api/3/issue/CASE-14?fields=summary,parent")"
    if ! printf '%s' "$removed" | grep -q '"key":"CASE-9"'; then
      break
    fi
    sleep 0.2
  done
  sleep 1
  shot 02p0-remove-child
  if ! printf '%s' "$removed" | python3 -I -c '
import json, sys

fields = json.load(sys.stdin)["fields"]
if fields["summary"] != "Smoke loose task" or fields.get("parent") is not None:
    sys.exit(1)
'; then
    echo "the fake still holds a parent on CASE-14: $removed" >&2
    exit 1
  fi
fi

large_fake_args="--scenario large-project=LARGE --scenario todo-page-fail=LARGE:12 --scenario todo-delay=LARGE:1500 --scenario large-project=LARGE2:1500:1530 --scenario todo-text-limited=LARGE2:20 --scenario todo-count-fail=LARGE2 --scenario large-project=WIDE:7000:7000:4500 --scenario progress-page-fail=WIDE:12 --scenario progress-delay=WIDE:1500 --scenario large-project=LARGE3 --scenario progress-count-fail=LARGE3 --scenario large-project=LARGE4:1500:1530 --scenario todo-text-limited=LARGE4:1 --scenario large-project=LARGE5 --scenario large-picks=LARGE5 --scenario todo-delay=LARGE5:1500 --scenario progress-delay=LARGE5:1500 --scenario whole-project=WHOLE"
cargo xtask fake-jira --port 18789 $large_fake_args >"$out/fake-large.out" 2>"$out/fake-large.err" &
pids+=("$!")
for _ in $(seq 1 100); do
  if timeout 2 bash -c 'exec 3<>/dev/tcp/127.0.0.1/18789' 2>/dev/null; then
    break
  fi
  sleep 0.3
done

scroll_rows_down() {
  if [ "${xdo[0]}" = "xdotool" ]; then
    timeout 120 xdotool mousemove 700 500 click --repeat "$1" --delay 2 5
  else
    timeout 120 "${xdo[@]}" mousemove 700 500 scroll down "$1"
  fi
}

scroll_until() {
  for _ in $(seq 1 12); do
    scroll_rows_down 300
    sleep 1
    if timeout 15 python3 -I "$root/scripts/atspi_ids.py" "$@" >/dev/null 2>&1; then
      return 0
    fi
  done
  echo "scrolling never showed $*" >&2
  exit 1
}

refill() {
  timeout 20 "${xdo[@]}" key ctrl+a
  timeout 20 "${xdo[@]}" type --delay 20 "$1"
}

exact_count() {
  local text=""
  for _ in $(seq 1 60); do
    text="$(shows --name issues-count)" || exit 1
    case "$text" in
      [0-9]*" issue" | [0-9]*" issues")
        echo "$text"
        return 0
        ;;
    esac
    sleep 0.5
  done
  echo "the issues count never turned exact: $text" >&2
  return 1
}

count_reads() {
  local text=""
  for _ in $(seq 1 60); do
    text="$(timeout 60 python3 -I "$root/scripts/atspi_ids.py" --name issues-count 2>/dev/null)"
    case "$text" in
      $1) return 0 ;;
    esac
    sleep 0.5
  done
  echo "the issues count never read $1: $text" >&2
  return 1
}

filter_by() {
  timeout 20 "${xdo[@]}" key Escape
  timeout 20 "${xdo[@]}" key slash
  refill "$1"
}

timeout 20 "${xdo[@]}" key Escape
click_id sign-out
shows site
click_id site
refill "http://127.0.0.1:18789"
timeout 20 "${xdo[@]}" key Tab
refill "ana.ruiz@acme-labs.test"
timeout 20 "${xdo[@]}" key Tab
refill "fake-jira-token"
timeout 20 "${xdo[@]}" key Return
shows project-LARGE
click_id project-LARGE
sleep 18
scroll_until todo-load-more
sleep 1
shot 20a-todo-cut-off-load-more

click_id todo-load-more
sleep 0.5
shot 20b-todo-loading-more

sleep 4
scroll_until todo-page-retry
sleep 1
shot 20c-todo-page-failed

filter_by "export"
sleep 0.5
shot 20d-todo-filtering
sleep 3

filter_by "gateway"
sleep 3
shows todo-no-match
shows --gone group-to-do-to-do
shot 20g-todo-no-match
filter_by ""
timeout 20 "${xdo[@]}" key BackSpace
timeout 20 "${xdo[@]}" key Escape

filter_by 'export "timeout'
sleep 4
shows issues-refused issues-refused-retry
shot 20h-todo-refused-filter
click_id issues-refused-retry
sleep 0.5
shot 20i-todo-refused-retrying
sleep 4
shows issues-refused-text-2
filter_by ""
timeout 20 "${xdo[@]}" key BackSpace
timeout 20 "${xdo[@]}" key Escape
shows --gone issues-refused

click_id project-LARGE4
sleep 4
filter_by "export"
shows issues-refused issues-refused-retry
sleep 1
shot 20j-todo-four-tries
filter_by ""
timeout 20 "${xdo[@]}" key BackSpace
timeout 20 "${xdo[@]}" key Escape
shows --gone issues-refused

click_id project-LARGE5
count_reads "about *" || exit 1
manager_hex="$(printf '%s' 5b10ac8d82e05b22cc7d4ef5 | xxd -p | tr -d '\n')"
click_id issues-pill-assignee
click_id "issues-pill-assignee-value-$manager_hex"
timeout 20 "${xdo[@]}" key Escape
shows --gone "issues-pill-assignee-value-$manager_hex"
click_id issues-pill-priority
click_id issues-pill-priority-value-31
timeout 20 "${xdo[@]}" key Escape
sleep 0.6
count_text="$(shows --name issues-count)" || exit 1
if [ "$count_text" != "Filtering…" ]; then
  echo "the LARGE5 count reads: $count_text while the picks are asked" >&2
  exit 1
fi
shot 20k-picks-filtering
first_count="$(exact_count)" || exit 1
echo "the LARGE5 picks settle on: $first_count"
shot 20l-picks-settled
click_id issues-pill-priority
shows --unticked issues-pill-priority-value-32
click_id issues-pill-priority-value-32
sleep 0.6
count_text="$(shows --name issues-count)" || exit 1
if [ "$count_text" != "Filtering…" ]; then
  echo "the LARGE5 count reads: $count_text while the second priority is asked" >&2
  exit 1
fi
count_text="$(exact_count)" || exit 1
shows --gone issues-refused
if [ "$count_text" = "$first_count" ]; then
  echo "the LARGE5 count stays at $count_text after the second priority" >&2
  exit 1
fi
shows --ticked issues-pill-priority-value-31
shows --ticked issues-pill-priority-value-32
echo "the LARGE5 picks with a second priority settle on: $count_text"
shot 20m-picks-second-value
timeout 20 "${xdo[@]}" key Escape
shows --gone issues-pill-priority-value-32
click_id issues-clear-filters
sleep 2

click_id project-LARGE2
sleep 4
count_text="$(shows --name issues-count)" || exit 1
if [ "$count_text" != "Count unavailable" ]; then
  echo "the LARGE2 count reads: $count_text" >&2
  exit 1
fi
shot 20f-todo-count-unavailable

filter_by "export"
shows issues-throttle issues-throttle-stop
sleep 1
shot 20e-todo-throttled-stop
shows --steady issues-throttle
click_id issues-throttle-stop
shows --gone issues-throttle

filter_by ""
timeout 20 "${xdo[@]}" key BackSpace
timeout 20 "${xdo[@]}" key Escape
sleep 3
click_id issues-show-done
sleep 3
click_id group-in-progress-in-progress
sleep 1
click_id group-to-do-to-do
shows group-done-done
sleep 1
shot 21e-done-shown

click_id project-WIDE
sleep 18
click_id group-in-progress-in-progress
shows progress-load-more
sleep 1
shot 21a-progress-cut-off-load-more

click_id progress-load-more
sleep 0.5
shot 21b-progress-loading-more

sleep 4
shows progress-page-retry
sleep 1
shot 21c-progress-page-failed

click_id project-LARGE3
sleep 4
for _ in $(seq 1 60); do
  progress_head="$(shows --name group-in-progress-in-progress)" || exit 1
  case "$progress_head" in
    *navailable*) break ;;
  esac
  sleep 0.5
done
case "$progress_head" in
  *navailable*) ;;
  *)
    echo "the LARGE3 In progress header reads: $progress_head" >&2
    exit 1
    ;;
esac
shot 21d-progress-count-unavailable

click_id project-LARGE
sleep 4
click_id issues-show-done
sleep 18
scroll_until done-load-more
sleep 1
shot 21f-done-cut-off

click_id project-CASE
sleep 4
click_id issues-show-done
shows group-done-done
sleep 1
shot 21g-every-group-whole

click_id project-WHOLE
count_reads "300 issues" || exit 1
click_id group-in-progress-in-progress
sleep 1
shot 22a-whole-unfiltered
click_id group-in-progress-in-progress

task_id="$(curl -s -u ana.ruiz@acme-labs.test:fake-jira-token http://127.0.0.1:18789/rest/api/3/issue/createmeta/WHOLE/issuetypes |
  python3 -I -c 'import json, sys; print(next(kind["id"] for kind in json.load(sys.stdin)["issueTypes"] if kind["name"] == "Task"))')" || exit 1
sam_hex="$(printf '%s' fake-sam-0001 | xxd -p | tr -d '\n')"
click_id "issues-type-$task_id"
click_id issues-pill-assignee
click_id "issues-pill-assignee-value-$sam_hex"
timeout 20 "${xdo[@]}" key Escape
shows --gone "issues-pill-assignee-value-$sam_hex"
whole_count="$(exact_count)" || exit 1
if [ "$whole_count" != "12 issues" ]; then
  echo "the WHOLE count reads: $whole_count for Task and Sam Rivera" >&2
  exit 1
fi
shows --gone todo-load-more
shows --gone progress-load-more
shows --gone issues-throttle
sleep 1
shot 22b-whole-task-sam

filter_by "claims"
shows issues-no-match-search issues-no-match-clear
sleep 1
shot 22c-whole-no-match

if grep -q "fake-jira does not serve" "$out/fake-large.err"; then
  echo "the large fake-jira reported an unserved route" >&2
  exit 1
fi

if grep -q "fake-jira does not serve" "$out/fake.err"; then
  echo "fake-jira reported an unserved route" >&2
  exit 1
fi
exit 0
