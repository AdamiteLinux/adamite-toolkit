#!/bin/sh
# Measures how fast the greeter starts and draws, in a container, and fails if it's slower than it should be.
# Nothing shows up on the screen. Close other programs first, since they change the numbers.
set -e
cd "$(dirname "$0")"
podman build -q -t adamite-greeter-dev -f Containerfile.dev .
podman run --rm --init --security-opt label=disable -v "$PWD:/w" -v "$PWD/../keyboard:/keyboard:ro" -w /w -v adamite-greeter-cargo:/root/.cargo \
    adamite-greeter-dev sh -c '
        cargo build --release
        install -m755 target/release/adamite-greeter data/adamite-greeter-* /usr/bin/
        exec dbus-run-session python3 bench.py'
