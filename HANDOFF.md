# Adamite Toolkit handoff

## Goal

Make Hyprland plugin management feel native on Adamite without shipping a C++ build environment in the bootc image. Users run `hyprpm add`, `hyprpm update`, and `hyprpm reload` in their normal Adamite terminal. Plugin compilation runs as the user inside the existing **Space (Fedora)** from the launcher.

Keep upstream `hyprpm` as the manager. Adamite should supply setup, version checks, RPM packaging, and a narrow build backend—not its own manifest parser, commit pinning, plugin state format, or loader. Treat curated, signed plugin RPMs as a separate product decision, not a prerequisite.

## Starting point

- [Adamite's image package manifest](../adamite/.github/scripts/image-packages.sh) currently requests `hyprpm` in the sessions batch from the signed Adamite RPM repo. The [candidate image check](../adamite/.github/scripts/check-candidate-image.sh) runs `hyprpm --help` and syntax-checks a source file against the plugin headers. The Space backend does not exist yet.
- [`adamite-pkgs` Hyprland spec](../adamite-pkgs/specs/hyprland/hyprland.spec) builds the compositor and the `hyprpm` subpackage from the same pinned source. The subpackage currently includes the plugin headers, `hyprland.pc`, and hard dependencies on the native compiler and build tools. [The existing patch](../adamite-pkgs/specs/hyprland/hyprpm-packaged-headers.patch) makes `hyprpm` use RPM-installed headers instead of downloading headers and running their install step as root. Keep that security property.
- The scoped Fedora 45 build measured **2.23 MiB** for `hyprpm` and its matching headers. The net addition including tools and dependencies was **241.65 MiB** against the running Adamite RPM set, with weak dependencies disabled. This is installed file size, not compressed image size or the size of a Fedora Space.
- Anatase's [launcher shortcut](https://github.com/anatase-org/spaces/blob/master/data/applications/spaces-fedora.desktop) runs `spaces enter fedora`. [The Fedora recipe](https://github.com/anatase-org/spaces/blob/master/src/spaces/distro/fedora.py) offers Fedora 45 but defaults to 44 in the upstream code checked for this handoff. Check the actual Space; do not assume the host and guest releases match.
- The RPM changes were verified with a scoped local build. This handoff does not assume the new packages have been signed and published.

## Recommended implementation

### 1. Split the host manager from the Space SDK

- Keep `/usr/bin/hyprpm`, its completions, and the metadata needed for host-side ABI checks in the host RPM. Keep the exact Hyprland RPM dependency. Preserve existing plugin state and CLI behavior.
- Add an SDK subpackage (suggested name: `adamite-hyprland-plugin-sdk`) built by the same `hyprland.spec`. Move the plugin headers, `hyprland.pc`, compiler, build tools, and development dependencies to the SDK. Leaving the `.pc` file on the host can pull development dependencies back in through RPM's automatic dependency generation.
- Record the Hyprland RPM version-release, architecture, upstream commit, and build ABI identity in metadata the host and SDK can compare. The Space needs the matching SDK, not a second running compositor. Keep the upstream release commit pin and [release updater](../adamite-pkgs/update-packages.py) working together.
- Adjust the packaged-headers patch: on the host, verify the running compositor and installed build identity without requiring the SDK. Before a Space build, verify the guest SDK and headers. `hyprpm list` and `reload` must not depend on being able to start a compiler; `reload` still rejects stale plugin ABIs.

### 2. Add a narrow Space build backend

- Intercept the two upstream build-step paths in [`PluginManager.cpp`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/hyprpm/src/core/PluginManager.cpp): adding a repository and rebuilding plugins during update. Leave repository parsing, fetches, approvals, commit selection, state, and compositor IPC on the host.
- Pass the build directory and manifest step explicitly to `spaces enter fedora -- …`. Run the manifest command inside the guest as the logged-in user, with the guest SDK and toolchain. Keep the existing build-step order, stream its output, and propagate the real exit status. Pass paths as arguments instead of interpolating them into shell command text.
- Use a dedicated build folder shared with that Space and a fresh job directory for each build. Upstream currently stages under `$XDG_RUNTIME_DIR/hyprpm`; do not mount the host runtime directory to make that path work. Do not forward the compositor socket, SSH/GPG agents, or the whole home directory just to compile plugins.
- Check build output in the fresh workspace before handing it to the host's existing install path. Reject missing outputs and paths that escape staging. A failed build must not overwrite a working artifact or advance its recorded ABI. If the compositor ABI changed, never load an old plugin while waiting for a rebuild.
- Do not install packages, create or replace a Space, or enable a service as a side effect of `hyprpm add` or `update`. No daemon or separate desktop app is needed.

### 3. Make setup and errors understandable

- Start with one small Toolkit setup/check command. It should confirm that the existing `fedora` Space is usable, the shared folder is accessible on both sides, and the correct signed SDK is installed. Offer the exact install or update action when something is missing; require an explicit user action before changing the Space. Verify how to detect a missing Space without invoking an `enter` path that creates one.
- For initial setup, use `spaces create fedora --no-enable` only if there is no existing Space the user wants to keep. Select the matching Fedora release explicitly and share just the build folder. Reuse a compatible Space; if it is Fedora 44 or otherwise mismatched, explain the mismatch and let the user choose how to handle it. Do not recreate their launcher Space automatically.
- Before a build, show the expected and found Fedora release and SDK identity on failure. If Hyprland has been updated on disk but not restarted, say so. Avoid opaque compiler or plugin loader errors for these known mismatches.
- Keep upstream's explicit trust prompt for plugin repositories. A Space reduces host exposure during compilation, but loading a plugin runs its code in the host compositor. Build and load only trusted plugins.

## Acceptance and release

1. On a clean Adamite candidate, `hyprpm --help` works and the sessions transaction does not newly pull in `gcc-c++`, CMake, or the SDK. Replace the host SDK compile check with a host CLI and package-footprint check; test actual header compilation in the SDK environment.
2. From a real Hyprland session, use host `hyprpm` to add a pinned, trusted plugin, compile it in the existing Fedora 45 Space, then load, reload, disable, and remove it. Verify it loads on the host, not merely that a compiler produced a `.so`.
3. Exercise a missing Space, Fedora 44, missing SDK, mismatched SDK, a shared path containing spaces, a failing build, and an installed/running Hyprland mismatch. Check actionable diagnostics, correct exit status, and preservation of existing state and artifacts. Test an ABI-changing upgrade with an SDK update and plugin rebuild.
4. Measure installed footprint again against the same Adamite baseline with weak dependencies off. Report host delta and Space delta separately; moving the toolchain off the image does not make it free on disk.
5. Publish the signed matching RPM set through `adamite-pkgs` before switching Adamite to require it. Keep the pinned repo key and allowlist, document the setup in Adamite's [readme](../adamite/readme.md), and update the [testing guide](../adamite/documentation/TESTING.md). Do not trigger a publishing workflow or switch the host deployment as a test.
