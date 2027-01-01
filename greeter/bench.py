"""The measuring part of bench.sh. Cage draws to a pretend screen at 120 Hz, and WAYLAND_DEBUG makes the
greeter write down when it hears of a key and when it hands over a picture."""

import datetime
import glob
import json
import os
import re
import socket
import statistics
import struct
import subprocess
import sys
import threading
import time

# About twice what a 2023 laptop needs, so only a real step back fails. A key can wait 17 ms for GTK, which
# draws in steps while the cursor blinks.
MOST_MS = {"Start": 130, "Start, nothing cached": 350, "Key to picture": 40}
LEAST_FPS = 100
RUN = "/run/bench"
LOG = f"{RUN}/log"
ENV = os.environ | {
    "PATH": f"{RUN}/bin:{os.environ['PATH']}",
    "XDG_RUNTIME_DIR": RUN,
    "GREETD_SOCK": f"{RUN}/greetd",
    "WLR_BACKENDS": "headless",
    "WLR_LIBINPUT_NO_DEVICES": "1",
    "WLR_RENDERER": "pixman",
}
SCRIPTS = {
    "adamite-greeter": f"WAYLAND_DEBUG=client exec /usr/bin/adamite-greeter 2>{LOG}",
    "adamite-greeter-screen": "wlr-randr --output HEADLESS-1 --custom-mode 1920x1080@120\n"
    "exec /usr/bin/adamite-greeter-screen",
}


def greetd():
    """Asks everyone for a password. Nothing here logs in."""
    server = socket.socket(socket.AF_UNIX)
    server.bind(ENV["GREETD_SOCK"])
    server.listen()
    question = {"type": "auth_message", "auth_message_type": "secret", "auth_message": "Password: "}

    def serve(client):
        while size := client.recv(4):
            request = json.loads(client.recv(struct.unpack("=I", size)[0], socket.MSG_WAITALL))
            reply = {"type": "success"} if request["type"] == "cancel_session" else question
            reply = json.dumps(reply).encode()
            client.sendall(struct.pack("=I", len(reply)) + reply)

    while True:
        threading.Thread(target=serve, args=[server.accept()[0]], daemon=True).start()


def events(what, since):
    """When the greeter wrote this down, in seconds since 1970."""
    found = []
    with open(LOG) as log:
        for line in log:
            if what in line and (clock := re.match(r"\[(\d+):(\d+):(\d+)\.(\d+)\]", line)):
                at = datetime.datetime.now().replace(**dict(zip(
                    ("hour", "minute", "second", "microsecond"), map(int, clock.groups())
                ))).timestamp()
                if at >= since:
                    found.append(at)
    return found


def pictures(since):
    return events(".attach(wl_buffer", since)


def start():
    """Starts what greetd would. Gives the process and the milliseconds to the first picture."""
    open(LOG, "w").close()
    begun = time.time()
    greeter = subprocess.Popen(["adamite-greeter-session"], env=ENV, stderr=subprocess.DEVNULL)
    while not (shown := pictures(begun)):
        if time.time() > begun + 20:
            sys.exit("The greeter didn't start.")
        time.sleep(0.02)
    time.sleep(0.7)
    return greeter, (shown[0] - begun) * 1000


def stop(greeter):
    greeter.terminate()
    greeter.wait(5)


def forget_files():
    """Makes the next start read everything from the disk, as after turning the computer on."""
    for top in ("/usr/bin", "/usr/lib64", "/usr/share", "/etc"):
        for folder, _, names in os.walk(top):
            for path in (os.path.join(folder, name) for name in names):
                if os.path.isfile(path):
                    with open(path, "rb") as file:
                        os.posix_fadvise(file.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)


def press(key):
    """Gives the time the greeter heard of it. wtype's first key can get lost, so that one is Shift."""
    begun = time.time()
    wayland = ENV | {"WAYLAND_DISPLAY": "wayland-0"}
    subprocess.run(["wtype", "-k", "Shift_L", "-s", "20", "-k", key], env=wayland, check=True)
    time.sleep(0.5)
    return events(".key(", begun)[-2]  # The last one is letting go.


def programs():
    names = set()
    for path in glob.glob("/proc/[0-9]*/comm"):
        try:
            with open(path) as file:
                names.add(file.read().strip())
        except OSError:
            pass  # It ended in the meantime.
    return names


def main():
    os.makedirs(f"{RUN}/bin", mode=0o700)
    for name, script in SCRIPTS.items():
        with open(f"{RUN}/bin/{name}", "w") as file:
            file.write(f"#!/bin/sh\n{script}\n")
        os.chmod(file.name, 0o755)
    threading.Thread(target=greetd, daemon=True).start()

    took, before = {}, programs()
    stop(start()[0])  # This one fills the cache.
    for name, prepare in (("Start", lambda: None), ("Start, nothing cached", forget_files)):
        times = []
        for _ in range(10):
            prepare()
            greeter, ms = start()
            times.append(ms)
            stop(greeter)
        took[name] = statistics.median(times)

    greeter, _ = start()
    extra = programs() - before - {"adamite-greeter", "cage", "yes"}
    delays = [(pictures(at)[0] - at) * 1000 for at in [press("x") for _ in range(10)]]
    took["Key to picture"] = statistics.median(delays)
    for _ in range(3):
        press("Tab")
    rates = []
    for _ in range(10):  # Opens and closes the touch keyboard.
        moving = pictures(press("space"))
        moving = [at for at in moving if at < moving[0] + 0.2]
        rates.append((len(moving) - 1) / (moving[-1] - moving[0]))
    rate = statistics.median(rates)
    stop(greeter)

    failed = bool(extra) or rate < LEAST_FPS
    for name, ms in took.items():
        failed |= ms > MOST_MS[name]
        print(f"{name:24}{ms:6.1f} ms  (at most {MOST_MS[name]})")
    print(f"{'Keyboard sliding':24}{rate:6.1f} pictures a second  (at least {LEAST_FPS}, the screen shows 120)")
    print(f"{'Other programs started':24}{' '.join(sorted(extra)) or '  none'}")
    sys.exit("Slower than it should be." if failed else 0)


main()
