#!/bin/sh
# Builds ./adamite-gui. Needs what AGENTS.md lists for the window.
# Blood compiles external packages without inline assembly, which pkg/ui needs on Linux, so the
# build happens inside a Blood checkout, where ui is a local package.
set -eu
tag=v0.0.29
root=$(cd "$(dirname "$0")/.." && pwd)
repo=$root/target/blood
[ -d "$repo" ] || git clone -q --depth 1 --branch "$tag" https://github.com/anomalyco/blood "$repo"
# ui ignores touchscreens on Wayland. Drop this once Blood handles wl_touch itself.
grep -q wl_touch "$repo/pkg/ui/linux/wayland_linux.c" || patch -d "$repo" -p1 < "$root/tools/ui-touch.patch"
"$root/tools/add-wgpu.sh" "$repo"
rm -rf "$repo/pkg/adamite" "$repo/pkg/adamite-gui"
mkdir -p "$repo/pkg/adamite"
cp -r "$root/package.blood" "$root/src" "$repo/pkg/adamite/"
cp -r "$root/gui" "$repo/pkg/adamite-gui"
# Blood can't include a file in a program, so the icons become text here.
{
    echo 'namespace adamite.gui'
    for icon in bazaar vscode brave-origin code-cursor intellij-idea pycharm android-studio github-desktop nix flatpak; do
        echo "const $(echo "$icon" | tr a-z- A-Z_)_ICON: str = \"$(base64 -w0 "$root/gui/icons/$icon.png")\""
    done
} > "$repo/pkg/adamite-gui/icons.blood"
cd "$repo"
# blood test exits 2 when it refuses tests in other packages, so check its summary instead.
summary=$(blood test adamite.gui -k "page" 2>&1 | tail -1) || true
echo "$summary"
case "$summary" in *" failed=0 "*) ;; *) exit 1 ;; esac
case "$summary" in *" passed=0 "*) exit 1 ;; esac
blood build adamite.gui.main -o "$root/adamite-gui"
# ui builds even without what it needs to draw, and then can't open a window.
if grep -aq 'ui linux: built without' "$root/adamite-gui"; then
    echo "adamite-gui was built without wgpu-native, so it can't open a window" >&2
    exit 1
fi
