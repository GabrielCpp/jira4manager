import sys
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib


def collect(node, found):
    try:
        found.add(node.get_accessible_id() or "")
        children = [node.get_child_at_index(at) for at in range(node.get_child_count())]
    except GLib.Error:
        return
    for child in children:
        if child is not None:
            collect(child, found)


def region_ids_reach_atspi(expected, seconds=20):
    deadline = time.monotonic() + seconds
    while True:
        found = set()
        collect(Atspi.get_desktop(0), found)
        missing = [name for name in expected if name not in found]
        if not missing or time.monotonic() > deadline:
            return missing
        time.sleep(0.5)


if __name__ == "__main__":
    absent = region_ids_reach_atspi(sys.argv[1:])
    if absent:
        sys.exit("AT-SPI holds no accessible_id " + ", ".join(absent))
    print("AT-SPI holds every accessible_id asked for: " + ", ".join(sys.argv[1:]))
