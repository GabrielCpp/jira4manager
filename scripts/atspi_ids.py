import argparse
import sys
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib


def collect(node, found, buttons):
    try:
        found.add(node.get_accessible_id() or "")
        if node.get_role() == Atspi.Role.PUSH_BUTTON:
            buttons.add(node.get_name() or "")
        children = [node.get_child_at_index(at) for at in range(node.get_child_count())]
    except GLib.Error:
        return
    for child in children:
        if child is not None:
            collect(child, found, buttons)


def region_ids_reach_atspi(expected, seconds=20):
    deadline = time.monotonic() + seconds
    while True:
        found = set()
        buttons = set()
        collect(Atspi.get_desktop(0), found, buttons)
        missing = [name for name in expected if name not in found]
        if not missing or time.monotonic() > deadline:
            return missing, buttons
        time.sleep(0.5)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("ids", nargs="+")
    parser.add_argument("--no-button", action="append", default=[])
    asked = parser.parse_args()
    absent, buttons = region_ids_reach_atspi(asked.ids)
    if absent:
        sys.exit("AT-SPI holds no accessible_id " + ", ".join(absent))
    unwanted = [name for name in asked.no_button if name in buttons]
    if unwanted:
        sys.exit("AT-SPI holds a button named " + ", ".join(unwanted))
    print("AT-SPI holds every accessible_id asked for: " + ", ".join(asked.ids))
