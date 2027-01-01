{
  # Build environment for Adamite's Blood and Rust code: `nix develop` gives Blood 0.0.29 with clang and the
  # libraries its window needs, and `nix develop .#keyboard` gives the Rust keyboard's tools.
  description = "Build environment for Adamite's Blood and Rust tools";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      forAll = f: nixpkgs.lib.genAttrs [ "x86_64-linux" ] (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAll (pkgs: {
        # Upstream's prebuilt compiler, checked against the release's SHA256SUMS.txt. Its std-store sits
        # beside the binary, so the whole archive goes under libexec.
        blood = pkgs.stdenv.mkDerivation {
          pname = "blood";
          version = "0.0.29";
          src = pkgs.fetchurl {
            url = "https://github.com/anomalyco/blood/releases/download/v0.0.29/blood-0.0.29-linux-x86_64.tar.gz";
            sha256 = "9b79537d6096747979ea1d63d92a14aacd4a041ab8e1b4c6e8e74329ab421083";
          };
          dontUnpack = true;
          nativeBuildInputs = [ pkgs.autoPatchelfHook ];
          buildInputs = [ pkgs.stdenv.cc.cc.lib ];
          installPhase = ''
            mkdir -p $out/libexec/blood $out/bin
            tar -xzf $src -C $out/libexec/blood
            ln -s $out/libexec/blood/blood $out/bin/blood
          '';
        };

        # wgpu-native's headers and static library, which Blood's ui links into the window.
        wgpu-native = pkgs.stdenvNoCC.mkDerivation {
          pname = "wgpu-native";
          version = "29.0.1.1";
          src = pkgs.fetchurl {
            url = "https://github.com/gfx-rs/wgpu-native/releases/download/v29.0.1.1/wgpu-linux-x86_64-release.zip";
            sha256 = "95a4d90c071005a98d03eab348beaa6b07e16eb00d1dcdb9f8348f75eb97ec5a";
          };
          nativeBuildInputs = [ pkgs.unzip ];
          dontUnpack = true;
          installPhase = ''
            mkdir -p $out && unzip -q $src -d $out
          '';
        };
      });

      devShells = forAll (pkgs:
        let
          blood = self.packages.${pkgs.stdenv.hostPlatform.system}.blood;
          windowLibs = with pkgs; [
            wayland wayland-protocols libxkbcommon libxcb xcb-util-cursor freetype harfbuzz fontconfig dbus
            vulkan-loader
          ];
        in
        {
          # Blood: the toolkit and the keyboard port. The installer port is still on Blood 0.0.19, in its container.
          default = pkgs.mkShell {
            packages = [ blood pkgs.clang pkgs.lld pkgs.gcc pkgs.pkg-config pkgs.unzip pkgs.git pkgs.patch ] ++ windowLibs;
            # Blood links programs with BLOOD_CC. This wrapper adds run paths for the window libraries, since
            # Blood only adds system folders such as /usr/lib64, and those programs run from the Nix store.
            BLOOD_CC = "${pkgs.writeShellScript "blood-cc" ''
              # Only links take the run paths, so compiling stays quiet.
              case " $* " in
                *" -c "* | *" -S "* | *" -E "*) exec ${pkgs.clang}/bin/clang "$@" ;;
              esac
              exec ${pkgs.clang}/bin/clang "$@" -Wl,-rpath,${pkgs.lib.makeLibraryPath windowLibs}
            ''}";
            WGPU_NATIVE = self.packages.${pkgs.stdenv.hostPlatform.system}.wgpu-native;
          };

          # The Rust keyboard, as test.sh builds it.
          keyboard = pkgs.mkShell {
            packages = with pkgs; [
              cargo clippy rustfmt gcc pkg-config gtk4 gtk4-layer-shell libxkbcommon
            ];
          };
        });
    };
}
