#!/usr/bin/env python3
import ctypes
import ctypes.util
import os
import sys
import time

SHIFT = "Shift_L"
MODIFIERS = {
    "ctrl": "Control_L",
    "control": "Control_L",
    "shift": SHIFT,
    "alt": "Alt_L",
    "super": "Super_L",
}
VIEWABLE = 2


class Attributes(ctypes.Structure):
    _fields_ = [
        ("x", ctypes.c_int),
        ("y", ctypes.c_int),
        ("width", ctypes.c_int),
        ("height", ctypes.c_int),
        ("border_width", ctypes.c_int),
        ("depth", ctypes.c_int),
        ("visual", ctypes.c_void_p),
        ("root", ctypes.c_ulong),
        ("klass", ctypes.c_int),
        ("bit_gravity", ctypes.c_int),
        ("win_gravity", ctypes.c_int),
        ("backing_store", ctypes.c_int),
        ("backing_planes", ctypes.c_ulong),
        ("backing_pixel", ctypes.c_ulong),
        ("save_under", ctypes.c_int),
        ("colormap", ctypes.c_ulong),
        ("map_installed", ctypes.c_int),
        ("map_state", ctypes.c_int),
        ("all_event_masks", ctypes.c_long),
        ("your_event_mask", ctypes.c_long),
        ("do_not_propagate_mask", ctypes.c_long),
        ("override_redirect", ctypes.c_int),
        ("screen", ctypes.c_void_p),
    ]


def load(name):
    path = ctypes.util.find_library(name)
    if path is None:
        raise SystemExit(f"xdo.py: library {name} not found")
    return ctypes.CDLL(path)


x11 = load("X11")
xtst = load("Xtst")
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
x11.XDefaultRootWindow.restype = ctypes.c_ulong
x11.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
x11.XFlush.argtypes = [ctypes.c_void_p]
x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
x11.XStringToKeysym.restype = ctypes.c_ulong
x11.XStringToKeysym.argtypes = [ctypes.c_char_p]
x11.XKeysymToKeycode.restype = ctypes.c_ubyte
x11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
x11.XKeycodeToKeysym.restype = ctypes.c_ulong
x11.XKeycodeToKeysym.argtypes = [ctypes.c_void_p, ctypes.c_ubyte, ctypes.c_int]
x11.XQueryTree.argtypes = [
    ctypes.c_void_p,
    ctypes.c_ulong,
    ctypes.POINTER(ctypes.c_ulong),
    ctypes.POINTER(ctypes.c_ulong),
    ctypes.POINTER(ctypes.POINTER(ctypes.c_ulong)),
    ctypes.POINTER(ctypes.c_uint),
]
x11.XFree.argtypes = [ctypes.c_void_p]
x11.XGetWindowAttributes.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.POINTER(Attributes)]
x11.XSetInputFocus.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_ulong]
x11.XDisplayWidth.argtypes = [ctypes.c_void_p, ctypes.c_int]
x11.XDisplayHeight.argtypes = [ctypes.c_void_p, ctypes.c_int]
xtst.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
xtst.XTestFakeButtonEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
xtst.XTestFakeMotionEvent.argtypes = [
    ctypes.c_void_p,
    ctypes.c_int,
    ctypes.c_int,
    ctypes.c_int,
    ctypes.c_ulong,
]

display = x11.XOpenDisplay(os.environ.get("DISPLAY", ":0").encode())
if not display:
    raise SystemExit("xdo.py: cannot open the display")
root = x11.XDefaultRootWindow(display)


def flush():
    x11.XSync(display, 0)


def windows():
    found = []
    top = ctypes.c_ulong()
    parent = ctypes.c_ulong()
    children = ctypes.POINTER(ctypes.c_ulong)()
    count = ctypes.c_uint()
    if not x11.XQueryTree(
        display, root, ctypes.byref(top), ctypes.byref(parent), ctypes.byref(children), ctypes.byref(count)
    ):
        return found
    for index in range(count.value):
        window = children[index]
        attributes = Attributes()
        if x11.XGetWindowAttributes(display, window, ctypes.byref(attributes)) and attributes.map_state == VIEWABLE:
            found.append((attributes.width * attributes.height, window))
    if count.value:
        x11.XFree(children)
    return found


def visible_window():
    found = windows()
    if not found:
        return None
    return max(found)[1]


def focus():
    window = visible_window()
    if window is not None:
        x11.XSetInputFocus(display, window, 1, 0)
        flush()


def keycode(name):
    keysym = x11.XStringToKeysym(name.encode())
    if keysym == 0:
        raise SystemExit(f"xdo.py: no key named {name}")
    return keysym


def press(keysym, down):
    code = x11.XKeysymToKeycode(display, keysym)
    if code == 0:
        raise SystemExit(f"xdo.py: no keycode for keysym {keysym}")
    xtst.XTestFakeKeyEvent(display, code, 1 if down else 0, 0)


def tap(keysym, shifted):
    code = x11.XKeysymToKeycode(display, keysym)
    needs_shift = shifted or (code != 0 and x11.XKeycodeToKeysym(display, code, 0) != keysym)
    shift = keycode(SHIFT)
    if needs_shift:
        press(shift, True)
    press(keysym, True)
    press(keysym, False)
    if needs_shift:
        press(shift, False)
    flush()


def chord(text):
    parts = text.split("+")
    held = [keycode(MODIFIERS[part.lower()]) for part in parts[:-1]]
    for keysym in held:
        press(keysym, True)
    key = parts[-1]
    keysym = keycode(key) if len(key) > 1 else ord(key)
    press(keysym, True)
    press(keysym, False)
    for keysym in reversed(held):
        press(keysym, False)
    flush()


def type_text(text, delay):
    for char in text:
        tap(ord(char), False)
        time.sleep(delay / 1000)


def click(button, times=1, pause=0.02):
    for _ in range(times):
        xtst.XTestFakeButtonEvent(display, button, 1, 0)
        xtst.XTestFakeButtonEvent(display, button, 0, 0)
        flush()
        time.sleep(pause)


def run(args):
    index = 0
    delay = 12
    while index < len(args):
        verb = args[index]
        index += 1
        if verb == "getdisplaygeometry":
            print(x11.XDisplayWidth(display, 0), x11.XDisplayHeight(display, 0))
        elif verb == "search":
            while index < len(args) and args[index].startswith("--"):
                index += 2 if args[index] == "--name" else 1
            if index < len(args) and not args[index].startswith("-") and args[index] in (".",):
                index += 1
            window = visible_window()
            if window is None:
                raise SystemExit(1)
            print(window)
        elif verb == "mousemove":
            xtst.XTestFakeMotionEvent(display, 0, int(args[index]), int(args[index + 1]), 0)
            flush()
            index += 2
        elif verb == "click":
            click(int(args[index]))
            index += 1
        elif verb == "scroll":
            direction = args[index]
            amount = int(args[index + 1])
            click(5 if direction == "down" else 4, amount, 0.05)
            index += 2
        elif verb == "key":
            focus()
            chord(args[index])
            index += 1
        elif verb == "type":
            if args[index] == "--delay":
                delay = int(args[index + 1])
                index += 2
            if args[index] == "--":
                index += 1
            focus()
            type_text(args[index], delay)
            index += 1
        elif verb == "focus":
            focus()
        else:
            raise SystemExit(f"xdo.py: unknown step {verb}")


if __name__ == "__main__":
    run(sys.argv[1:])
