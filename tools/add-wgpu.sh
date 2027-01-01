#!/bin/sh
# Puts wgpu-native, which Blood's ui draws with, in the Blood checkout $1. Fedora doesn't package it, and Blood
# only lets a package link from its own folder.
set -eu
ui=$1/pkg/ui
# The package build has already put its own copy there.
[ ! -e "$ui/linux/libwgpu_native.a" ] || exit 0
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -fsSL -o "$tmp/wgpu.zip" https://github.com/gfx-rs/wgpu-native/releases/download/v29.0.1.1/wgpu-linux-x86_64-release.zip
echo "95a4d90c071005a98d03eab348beaa6b07e16eb00d1dcdb9f8348f75eb97ec5a  $tmp/wgpu.zip" | sha256sum -c --quiet
unzip -q "$tmp/wgpu.zip" -d "$tmp"
sed -i 's|"-L/usr/local/lib", "-Wl,-rpath,/usr/local/lib"|"-Llinux"|' "$ui/package.blood"
cp -r "$tmp/include/webgpu" "$tmp/lib/libwgpu_native.a" "$ui/linux/"
