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


def find(node, wanted):
    try:
        if node.get_accessible_id() == wanted:
            return node
        children = [node.get_child_at_index(at) for at in range(node.get_child_count())]
    except GLib.Error:
        return None
    for child in children:
        found = None if child is None else find(child, wanted)
        if found is not None:
            return found
    return None


def centre_of(wanted, seconds=20):
    deadline = time.monotonic() + seconds
    while True:
        node = find(Atspi.get_desktop(0), wanted)
        if node is not None:
            box = node.get_component_iface().get_extents(Atspi.CoordType.SCREEN)
            if box.width > 0 and box.height > 0:
                return box.x + box.width // 2, box.y + box.height // 2
        if time.monotonic() > deadline:
            return None
        time.sleep(0.5)


def name_of(wanted, seconds=20):
    deadline = time.monotonic() + seconds
    while True:
        node = find(Atspi.get_desktop(0), wanted)
        if node is not None and node.get_name():
            return node.get_name()
        if time.monotonic() > deadline:
            return None
        time.sleep(0.5)


def spoken(node):
    try:
        text = node.get_text_iface()
        said = [node.get_role_name() or "", node.get_name() or ""]
        if text is not None:
            said.append(text.get_text(0, text.get_character_count()))
        children = [node.get_child_at_index(at) for at in range(node.get_child_count())]
    except GLib.Error:
        return []
    for child in children:
        if child is not None:
            said.extend(spoken(child))
    return said


def steady(wanted, gap=2.5, seconds=20):
    reads = []
    for _ in range(2):
        if reads:
            time.sleep(gap)
        deadline = time.monotonic() + seconds
        node = find(Atspi.get_desktop(0), wanted)
        while node is None and time.monotonic() <= deadline:
            time.sleep(0.5)
            node = find(Atspi.get_desktop(0), wanted)
        if node is None:
            return None
        reads.append(spoken(node))
    return reads


def ticks_as(wanted, ticked, seconds=20):
    deadline = time.monotonic() + seconds
    while True:
        node = find(Atspi.get_desktop(0), wanted)
        if node is not None:
            states = node.get_state_set()
            held = states.contains(Atspi.StateType.CHECKED) or states.contains(Atspi.StateType.PRESSED)
            if held == ticked:
                return True
        if time.monotonic() > deadline:
            return False
        time.sleep(0.5)


def gone(wanted, seconds=20):
    deadline = time.monotonic() + seconds
    while find(Atspi.get_desktop(0), wanted) is not None:
        if time.monotonic() > deadline:
            return False
        time.sleep(0.5)
    return True


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("ids", nargs="*")
    parser.add_argument("--no-button", action="append", default=[])
    parser.add_argument("--bounds")
    parser.add_argument("--gone")
    parser.add_argument("--name")
    parser.add_argument("--steady")
    parser.add_argument("--ticked")
    parser.add_argument("--unticked")
    asked = parser.parse_args()
    if asked.steady:
        reads = steady(asked.steady)
        if reads is None:
            sys.exit("AT-SPI holds no " + asked.steady + " to read twice")
        first, second = reads
        print("first read:  " + repr(first))
        print("second read: " + repr(second))
        if first != second:
            sys.exit("AT-SPI changed what " + asked.steady + " says between two reads")
        sys.exit(0)
    if asked.ticked and not ticks_as(asked.ticked, True):
        sys.exit("AT-SPI does not tick " + asked.ticked)
    if asked.unticked and not ticks_as(asked.unticked, False):
        sys.exit("AT-SPI ticks " + asked.unticked)
    if asked.ticked or asked.unticked:
        sys.exit(0)
    if asked.gone:
        if not gone(asked.gone):
            sys.exit("AT-SPI still holds " + asked.gone)
        sys.exit(0)
    if asked.name:
        name = name_of(asked.name)
        if name is None:
            sys.exit("AT-SPI holds no name for " + asked.name)
        print(name)
        sys.exit(0)
    if asked.bounds:
        centre = centre_of(asked.bounds)
        if centre is None:
            sys.exit("AT-SPI holds no bounds for " + asked.bounds)
        print(*centre)
        sys.exit(0)
    if not asked.ids:
        parser.error("name an accessible_id, --bounds, --gone, --name, --steady, --ticked or --unticked")
    absent, buttons = region_ids_reach_atspi(asked.ids)
    if absent:
        sys.exit("AT-SPI holds no accessible_id " + ", ".join(absent))
    unwanted = [name for name in asked.no_button if name in buttons]
    if unwanted:
        sys.exit("AT-SPI holds a button named " + ", ".join(unwanted))
    print("AT-SPI holds every accessible_id asked for: " + ", ".join(asked.ids))
