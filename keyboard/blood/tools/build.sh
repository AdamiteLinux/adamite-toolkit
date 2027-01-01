#!/bin/sh
# Tests the keyboard and builds ./adamite-keyboard. Run it in the Fedora distrobox from the main AGENTS.md.
# The window has to be built inside a Blood checkout, where ui is a local package.
set -eu
tag=v0.0.29
root=$(cd "$(dirname "$0")/.." && pwd)
repo=$root/target/blood
[ -d "$repo" ] || git clone -q --depth 1 --branch "$tag" https://github.com/anomalyco/blood "$repo"
# ui ignores touchscreens on Wayland. This also lets a layer window be taller than the room it takes.
grep -q wl_touch "$repo/pkg/ui/linux/wayland_linux.c" || git -C "$repo" apply "$root/tools/ui-touch.patch"
"$root/../../tools/add-wgpu.sh" "$repo"
rm -rf "$repo/pkg/keyboard" "$repo/pkg/keyboard-window"
mkdir -p "$repo/pkg/keyboard"
cp -r "$root"/*.blood "$root/native" "$repo/pkg/keyboard/"
cp -r "$root/window" "$repo/pkg/keyboard-window"
cd "$repo"
# blood test exits 2 when it refuses tests in other packages, so check its summary instead.
summary=$(blood test pkg/keyboard 2>&1 | tail -1) || true
echo "$summary"
case "$summary" in *" passed=0 "*) exit 1 ;; *" failed=0 "*) ;; *) exit 1 ;; esac
blood build keyboard.window.main -o "$root/adamite-keyboard"
# ui builds even without what it needs to draw, and then can't open a window.
if grep -aq 'ui linux: built without' "$root/adamite-keyboard"; then
    echo "built without wgpu-native, so it can't open a window" >&2
    exit 1
fi
