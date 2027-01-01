"""The testing part of lock-test.sh. Everything on the desktop runs as the person who locks it, as in real life."""

import os
import pathlib
import pwd
import re
import shutil
import socket
import subprocess
import sys
import time

CANT_LOCK = 3
SERVICE = pathlib.Path("data/adamite-lock.service").read_text()
FINGER = pathlib.Path("/tmp/finger")
PICTURES = pathlib.Path("/pictures")


class Desktop:
    def __init__(self, name):
        self.user = pwd.getpwnam(name)
        self.run_dir = pathlib.Path(f"/run/lock-test-{name}")
        self.run_dir.mkdir(mode=0o700)
        os.chown(self.run_dir, self.user.pw_uid, self.user.pw_gid)
        self.env = {
            "PATH": os.environ["PATH"], "HOME": self.user.pw_dir, "USER": name, "LOGNAME": name,
            "XDG_RUNTIME_DIR": str(self.run_dir), "WLR_BACKENDS": "headless", "WLR_HEADLESS_OUTPUTS": "2",
            "WLR_LIBINPUT_NO_DEVICES": "1", "WLR_RENDERER": "pixman",
        }
        self.labwc = self.start(["labwc"], stderr=subprocess.DEVNULL)
        until("labwc started", lambda: list(self.run_dir.glob("wayland-?")))
        self.env["WAYLAND_DISPLAY"] = next(self.run_dir.glob("wayland-?")).name
        until("the screens are on", lambda: "HEADLESS-2" in self.run("wlr-randr").stdout)
        self.notify = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
        self.notify.bind(str(self.run_dir / "notify"))
        os.chmod(self.run_dir / "notify", 0o777)
        self.notify.settimeout(10)

    def start(self, command, **more):
        user = self.user
        return subprocess.Popen(command, env=self.env | more.pop("env", {}), user=user.pw_uid, group=user.pw_gid,
                                extra_groups=[], cwd="/", **more)

    def run(self, *command):
        return subprocess.run(command, env=self.env, user=self.user.pw_uid, group=self.user.pw_gid,
                              extra_groups=[], cwd="/", capture_output=True, text=True, timeout=20)

    def lock(self, wait=True):
        """Starts the lock screen as its service does. Returns once that says it's locked."""
        env = dict(pair.split("=", 1) for line in re.findall(r"^Environment=(.*)", SERVICE, re.M) for pair in line.split())
        env["NOTIFY_SOCKET"] = str(self.run_dir / "notify")
        locker = self.start(re.search(r"^ExecStart=(.*)", SERVICE, re.M)[1].split(), env=env)
        if wait:
            check("it says when it's locked", self.notify.recv(100) == b"READY=1")
            time.sleep(1)
        return locker

    def is_locked(self):
        """Another lock screen gets refused then."""
        other = self.lock(wait=False)
        return other.wait(10) == CANT_LOCK

    def type(self, *keys):
        # The first key can get lost, so that one is Shift.
        self.run("wtype", "-k", "Shift_L", "-s", "50", *keys)
        time.sleep(0.3)

    def picture(self, name):
        if PICTURES.exists():
            self.run("grim", str(self.run_dir / "picture.png"))
            shutil.copy(self.run_dir / "picture.png", PICTURES / f"{name}.png")

    def stop(self):
        self.labwc.terminate()
        self.labwc.wait(5)


def check(what, passed):
    print("ok    " if passed else "FAILED", what, flush=True)
    if not passed:
        sys.exit(1)


def until(what, passed):
    end = time.time() + 10
    while not passed():
        if time.time() > end:
            check(what, False)
        time.sleep(0.05)


def main():
    ana = Desktop("ana")
    locker = ana.lock()
    ana.picture("locked")
    check("a second one is refused", ana.is_locked())
    ana.type("-k", "Return")
    ana.type("wrong", "-k", "Return")
    time.sleep(4)  # PAM makes a wrong password wait.
    ana.picture("wrong")
    check("a wrong password doesn't unlock", locker.poll() is None and ana.is_locked())
    ana.type("password", "-k", "Return")
    check("the right one does", locker.wait(10) == 0)

    locker = ana.lock()
    ana.type("wrong", "-k", "Escape")
    ana.type("password", "-k", "Return")
    check("Escape starts over without a wait", locker.wait(1) == 0)

    locker = ana.lock()
    ana.type("pass")
    for gone, back in (("HEADLESS-1", "HEADLESS-2"), ("HEADLESS-2", "HEADLESS-1")):
        ana.run("wlr-randr", "--output", gone, "--off")
        time.sleep(1)
        ana.picture(f"without-{gone}")
        check(f"it survives without {gone}", locker.poll() is None and ana.is_locked())
        ana.run("wlr-randr", "--output", gone, "--on")
        time.sleep(1)
    for screen in ("HEADLESS-1", "HEADLESS-2"):
        ana.run("wlr-randr", "--output", screen, "--off")
    time.sleep(1)
    check("it survives without any screen", locker.poll() is None)
    ana.run("wlr-randr", "--output", "HEADLESS-2", "--on")
    time.sleep(1)
    ana.picture("screen-back")
    ana.type("word", "-k", "Return")
    check("what was typed is still there", locker.wait(10) == 0)

    locker = ana.lock()
    locker.kill()
    locker.wait()
    time.sleep(0.5)
    ana.picture("crashed")
    locker = ana.lock()
    check("after a crash it can lock again", locker.poll() is None)
    ana.type("password", "-k", "Return")
    check("and unlock", locker.wait(10) == 0)

    def touch_reader():
        # Past the button that shows the password.
        ana.type("-k", "Tab", "-k", "Tab", "-k", "Return")

    locker = ana.lock()
    touch_reader()
    time.sleep(0.7)
    ana.picture("finger")
    check("it waits for the finger", locker.poll() is None)
    check("the right finger unlocks", locker.wait(10) == 0)

    FINGER.write_text("verify-no-match")
    locker = ana.lock()
    touch_reader()
    time.sleep(3)
    ana.picture("finger-wrong")
    time.sleep(6)
    check("the wrong finger doesn't", locker.poll() is None and ana.is_locked())
    ana.type("password", "-k", "Return")
    check("and the password still does", locker.wait(10) == 0)

    locker = ana.lock()
    touch_reader()
    time.sleep(1)
    ana.type("password", "-k", "Return")
    check("a password typed meanwhile unlocks afterwards", locker.wait(12) == 0)

    FINGER.write_text("none")
    locker = ana.lock()
    touch_reader()
    time.sleep(1)
    ana.picture("finger-none")
    check("without a saved finger it doesn't unlock", locker.poll() is None and ana.is_locked())
    ana.type("password", "-k", "Return")
    check("but the password does", locker.wait(10) == 0)

    pam = pathlib.Path("/etc/pam.d/adamite-lock")
    pam.rename("/tmp/adamite-lock")
    check("without its PAM file it doesn't lock", ana.lock(wait=False).wait(10) == CANT_LOCK)
    pathlib.Path("/tmp/adamite-lock").rename(pam)
    locker = ana.lock()
    ana.stop()
    check("it ends with the desktop", locker.wait(10) is not None)
    check("and doesn't come back", ana.lock(wait=False).wait(10) == CANT_LOCK)

    guest = Desktop("guest")
    locker = guest.lock()
    guest.picture("no-password")
    check("without a password it still locks", locker.poll() is None and guest.is_locked())
    guest.type("-k", "Return")
    check("and Enter unlocks", locker.wait(10) == 0)
    guest.stop()


main()
