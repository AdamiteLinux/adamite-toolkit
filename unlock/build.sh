#!/bin/sh
# Tests adamite-unlock and builds ./adamite-unlock. Run it in the Fedora distrobox from the main AGENTS.md.
# Blood only lets a package use another one in the same workspace, so this puts both in one.
set -eu
root=$(cd "$(dirname "$0")" && pwd)
all=$root/target/workspace
rm -rf "$all"
mkdir -p "$all/keyboard"
cp "$root"/../keyboard/blood/*.blood "$all/keyboard/"
cp -r "$root/../keyboard/blood/native" "$all/keyboard/"
mkdir "$all/unlock"
cp -r "$root"/*.blood "$root/native" "$all/unlock/"
cat > "$all/workspace.blood" <<'END'
Workspace { members: ["keyboard", "unlock"] }
END
cd "$all/unlock"
blood check
blood test
blood build unlock.main -o "$root/adamite-unlock"
