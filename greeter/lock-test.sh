#!/bin/sh
# Locks and unlocks labwc in a container, with real PAM, two pretend screens and nothing on the real one.
# With a folder, it also puts pictures of the lock screen there.
set -e
cd "$(dirname "$0")"
podman build -q -t adamite-greeter-dev -f Containerfile.dev .
podman run --rm --init --shm-size=1g --security-opt label=disable -v "$PWD:/w" -v "$PWD/../keyboard:/keyboard:ro" -w /w -v adamite-greeter-cargo:/root/.cargo \
    ${1:+-v "$(realpath "$1"):/pictures"} adamite-greeter-dev sh -c '
        cargo build --release
        install -m755 target/release/adamite-lock /usr/bin/
        install -m644 data/adamite-lock.pam /etc/pam.d/adamite-lock
        install -m644 data/adamite-lock-fingerprint.pam /etc/pam.d/adamite-lock-fingerprint
        mkdir -p /run/dbus
        dbus-daemon --system --fork
        python3 pretend-status.py &
        exec python3 lock-test.py'
