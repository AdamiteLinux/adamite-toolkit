#!/bin/sh
# Builds the greeter and opens it in a window, with Cage and greetd in a container.
# Everyone's password is "password", except for "guest", who has none. The sessions aren't installed
# there, so after a login the greeter comes back with that user in the middle. Ctrl+C stops it.
# The battery, Wi-Fi and fingerprint reader are pretend (see pretend-status.py): with the real system bus, the power button would be real too.
set -e
cd "$(dirname "$0")"
podman build -t adamite-greeter-dev -f Containerfile.dev .
# The security options only let GTK sandbox its image loaders inside the container.
podman run --rm --init --tz=local \
    --security-opt label=disable --security-opt seccomp=unconfined --security-opt unmask=ALL \
    -v "$PWD:/w" -v "$PWD/../keyboard:/keyboard:ro" -w /w -v adamite-greeter-cargo:/root/.cargo \
    -v "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY:/run/desktop" \
    -v /usr/share/wayland-sessions:/usr/share/wayland-sessions:ro \
    adamite-greeter-dev sh -c '
        cargo build --release
        install -m755 target/release/adamite-greeter data/adamite-greeter-* /usr/bin/
        # greetd runs the greeter as root here, whose files are elsewhere.
        sed s,/var/lib/greetd,/root, data/adamite-greeter.pam >/etc/pam.d/adamite-greeter
        sed -i "/^\[general\]/a service = \"adamite-greeter\"" /etc/greetd/config.toml
        mkdir -p /run/dbus
        dbus-daemon --system --fork
        python3 pretend-status.py &
        LD_PRELOAD=/usr/lib64/no-mlockall.so exec greetd'
