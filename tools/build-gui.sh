#!/bin/sh
# Builds ./adamite-gui. Needs what AGENTS.md lists for the window.
# Blood compiles external packages without inline assembly, which pkg/ui needs on Linux, so the
# build happens inside a Blood checkout, where ui is a local package.
set -eu
tag=v0.0.19
root=$(cd "$(dirname "$0")/.." && pwd)
repo=$root/target/blood
[ -d "$repo" ] || git clone -q --depth 1 --branch "$tag" https://github.com/anomalyco/blood "$repo"
rm -rf "$repo/pkg/adamite" "$repo/pkg/adamite-gui"
mkdir -p "$repo/pkg/adamite"
cp -r "$root/package.blood" "$root/src" "$repo/pkg/adamite/"
cp -r "$root/gui" "$repo/pkg/adamite-gui"
cd "$repo"
blood test adamite.gui -k "page"
blood build adamite.gui.main -o "$root/adamite-gui"
