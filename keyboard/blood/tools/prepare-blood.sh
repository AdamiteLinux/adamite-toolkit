#!/bin/sh
# Makes a Blood checkout with the touch patch, for building anything that opens a window. ui ignores
# touchscreens on Wayland, and this patch is kept here until Blood handles wl_touch itself.
set -eu
tag=v0.0.29
root=$(cd "$(dirname "$0")/.." && pwd)
repo=$root/target/blood
[ -d "$repo" ] || git clone -q --depth 1 --branch "$tag" https://github.com/anomalyco/blood "$repo"
grep -q wl_touch "$repo/pkg/ui/linux/wayland_linux.c" || git -C "$repo" apply -p1 "$root/tools/ui-touch.patch"
echo "$repo is ready"
