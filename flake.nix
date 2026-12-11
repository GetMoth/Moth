{
  description = "Moth — Rust/Tauri dev shell and package";

  inputs = {
    nixpkgs.url = "nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    fenix = {
      url = "github:nix-community/fenix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, flake-utils, fenix }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = import nixpkgs { inherit system; };

        runtimeLibs = with pkgs; [
          webkitgtk_4_1
          gtk3
          cairo
          gdk-pixbuf
          glib
          dbus
          openssl
          librsvg
          libsoup_3
          at-spi2-atk
          atkmm
          pango
          harfbuzz
          libayatana-appindicator
          libglvnd
          mesa
          glib-networking
        ];

        # The React app, built first so `app/dist` exists when cargo embeds it (tauri.conf.json
        # frontendDist = ../app/dist). Regenerate npmDepsHash whenever app/package-lock.json changes:
        #   nix run --inputs-from . nixpkgs#prefetch-npm-deps -- app/package-lock.json
        frontend = pkgs.buildNpmPackage {
          pname = "moth-frontend";
          version = "0.1.2";
          src = pkgs.lib.fileset.toSource {
            root = ./.;
            fileset = pkgs.lib.fileset.unions [ ./app ./moth-core/testdata ./moth-core/src/i18n/catalogues/ui ];
          };
          sourceRoot = "source/app";
          npmDepsHash = "sha256-wZHfAGHTDD8r4TOIhEhUzugXN2emCh+nF4WlgDf1A1s=";
          installPhase = ''
            runHook preInstall
            cp -r dist $out
            runHook postInstall
          '';
        };

        # First launch copies an existing checkout's data once (src-tauri/README.md "Install paths").
        # Override with MOTH_LEGACY_REPO_ROOT; the guard keeps other machines from seeing a bogus path.
        legacyRootFallback = "$HOME/Projects/moth/code";

        # Rebuilds from the local checkout and swaps the profile; scripts/update.sh, docs/UPDATING.md.
        mothUpdate = pkgs.writeShellApplication {
          name = "moth-update";
          runtimeInputs = with pkgs; [ git coreutils gnused jq ];
          text = builtins.readFile ./scripts/update.sh;
        };

        # What the build was made from, shown in Settings -> About (src-tauri/src/build_info.rs).
        # `self.rev` exists only for a clean, committed tree; `dirtyRev` is "<sha>-dirty".
        buildCommit = self.rev or (pkgs.lib.removeSuffix "-dirty" (self.dirtyRev or "unknown"));

        # The wrapper must not inherit a dev shell's or profile's library/plugin paths (src-tauri/README.md
        # "Install paths"): LD_LIBRARY_PATH is replaced, not prefixed, and every variable the GIO, GTK,
        # pixbuf and GStreamer loaders search is cleared before wrapGAppsHook3's inner wrapper sets the
        # package's own. GL: the package's own mesa (same glibc as the binary; the system's mesa under
        # /run/opengl-driver needs a newer glibc and fails to load) is tried first, then the NixOS driver
        # directory /run/opengl-driver (proprietary drivers; absent elsewhere, harmless).
        outerVars = [
            "LD_LIBRARY_PATH" "__EGL_VENDOR_LIBRARY_DIRS" "__EGL_VENDOR_LIBRARY_FILENAMES" "LIBGL_DRIVERS_PATH"
            "GST_PLUGIN_SYSTEM_PATH" "GST_PLUGIN_SYSTEM_PATH_1_0" "GST_PLUGIN_PATH" "GST_PLUGIN_PATH_1_0"
            "GST_PLUGIN_SCANNER" "GST_PLUGIN_SCANNER_1_0" "GST_REGISTRY" "GST_REGISTRY_1_0" "GST_REGISTRY_FORK"
            "GIO_EXTRA_MODULES" "GIO_MODULE_DIR" "GDK_PIXBUF_MODULEDIR" "GDK_PIXBUF_MODULE_FILE"
            "GTK_PATH" "GTK_EXE_PREFIX" "GTK_DATA_PREFIX" "GTK_IM_MODULE_FILE" "GSETTINGS_SCHEMA_DIR"
            "GI_TYPELIB_PATH" "XDG_DATA_DIRS"
        ];
        isolation = pkgs.lib.concatStringsSep " " (
          map (v: "--run 'export MOTH_OUTER_${v}=\"\${${v}-}\"'") outerVars
          ++ [
            "--set LD_LIBRARY_PATH '${pkgs.lib.makeLibraryPath runtimeLibs}:/run/opengl-driver/lib'"
            "--set __EGL_VENDOR_LIBRARY_DIRS '${pkgs.mesa}/share/glvnd/egl_vendor.d:/run/opengl-driver/share/glvnd/egl_vendor.d'"
          ]
          ++ map (v: "--unset ${v}") [
            "GST_PLUGIN_SYSTEM_PATH" "GST_PLUGIN_SYSTEM_PATH_1_0" "GST_PLUGIN_PATH" "GST_PLUGIN_PATH_1_0"
            "GST_PLUGIN_SCANNER" "GST_PLUGIN_SCANNER_1_0" "GST_REGISTRY" "GST_REGISTRY_1_0" "GST_REGISTRY_FORK"
            "GIO_EXTRA_MODULES" "GIO_MODULE_DIR" "GDK_PIXBUF_MODULEDIR" "GDK_PIXBUF_MODULE_FILE"
            "GTK_PATH" "GTK_EXE_PREFIX" "GTK_DATA_PREFIX" "GTK_IM_MODULE_FILE" "GSETTINGS_SCHEMA_DIR"
            "LIBGL_DRIVERS_PATH" "__EGL_VENDOR_LIBRARY_FILENAMES"
          ]
        );

        moth = pkgs.rustPlatform.buildRustPackage {
          pname = "moth";
          version = "0.1.2";

          # `self` is the flake's own git-tracked tree, which already excludes
          # files/data/ and files/config.json via .gitignore — see
          # src-tauri/README.md "Install paths".
          src = self;
          cargoRoot = "src-tauri";
          buildAndTestSubdir = "src-tauri";

          cargoLock = { lockFile = ./src-tauri/Cargo.lock; };

          env = {
            MOTH_BUILD_COMMIT = buildCommit;
            MOTH_BUILD_DIRTY = if self ? dirtyRev then "1" else "0";
            MOTH_BUILD_TIME = self.lastModifiedDate or "";
          };

          # `cargo build` (unlike `cargo tauri build`) does not turn this on: without it the binary
          # would load a dev server instead of the embedded frontend.
          buildFeatures = [ "tauri/custom-protocol" ];

          postPatch = ''
            mkdir -p app
            cp -r ${frontend} app/dist
            chmod -R u+w app/dist
          '';

          nativeBuildInputs = with pkgs; [ pkg-config wrapGAppsHook3 makeWrapper copyDesktopItems ];
          buildInputs = runtimeLibs;

          # Real desktop entry + icon; see src-tauri/README.md "Install paths".
          desktopItems = [
            (pkgs.makeDesktopItem {
              name = "app.getmoth.moth";
              desktopName = "Moth";
              comment = "What fits in your year, and where the time actually goes";
              exec = "moth";
              icon = "app.getmoth.moth";
              terminal = false;
              categories = [ "Game" "Utility" ];
            })
          ];

          postInstall = ''
            for size in 32x32 128x128; do
              install -Dm444 src-tauri/icons/$size.png \
                $out/share/icons/hicolor/$size/apps/app.getmoth.moth.png
            done
          '';

          postFixup = ''
            ln -s ${mothUpdate}/bin/moth-update $out/bin/moth-update
            wrapProgram $out/bin/moth \
              --run 'case "''${1:-}" in update | --update) shift; exec ${mothUpdate}/bin/moth-update "$@" ;; esac' \
              ${isolation} \
              --run 'if [ -z "''${MOTH_LEGACY_REPO_ROOT:-}" ] && [ -d "${legacyRootFallback}/files/data" ]; then export MOTH_LEGACY_REPO_ROOT="${legacyRootFallback}"; fi' \
              --run 'if [ -z "''${MOTH_REPO:-}" ] && [ -d "${legacyRootFallback}/.git" ]; then export MOTH_REPO="${legacyRootFallback}"; fi'
          '';

          doCheck = false;

          meta = {
            description = "Moth — personal game-backlog and session tracker";
            mainProgram = "moth";
          };
        };
      in
      {
        packages.default = moth;
        packages.moth = moth;
        packages.moth-update = mothUpdate;

        devShells.default = pkgs.mkShell {
          buildInputs = with pkgs; [
            rustc
            cargo
            clippy
            rust-analyzer
            cargo-tauri
            pkg-config
            nodejs_22
          ] ++ runtimeLibs;

          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtimeLibs;

          shellHook = ''
            echo "Moth dev shell — rustc $(rustc --version), cargo $(cargo --version)"
          '';
        };

        # Phone builds (Phase 19): `nix develop .#android`. Kept apart from the default shell so the desktop
        # package and its dev shell never depend on the Android toolchain (src-tauri/README.md "Android build").
        devShells.android =
          let
            androidPkgs = import nixpkgs {
              inherit system;
              config = { allowUnfree = true; android_sdk.accept_license = true; };
            };
            androidTargets = [ "aarch64-linux-android" "armv7-linux-androideabi" "x86_64-linux-android" "i686-linux-android" ];
            fenixPkgs = fenix.packages.${system};
            rustToolchain = fenixPkgs.combine (
              [ fenixPkgs.stable.toolchain ] ++ map (t: fenixPkgs.targets.${t}.stable.rust-std) androidTargets
            );
            android = androidPkgs.androidenv.composeAndroidPackages {
              platformVersions = [ "35" "36" ];
              buildToolsVersions = [ "35.0.0" "36.0.0" ];
              ndkVersions = [ "27.2.12479018" ];
              includeNDK = true;
              includeEmulator = false;
              includeSystemImages = false;
            };
            sdkRoot = "${android.androidsdk}/libexec/android-sdk";
          in
          pkgs.mkShell {
            buildInputs = [ rustToolchain pkgs.cargo-tauri pkgs.pkg-config pkgs.nodejs_22 pkgs.jdk17 pkgs.gradle android.androidsdk ] ++ runtimeLibs;

            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtimeLibs;
            JAVA_HOME = pkgs.jdk17.home;
            ANDROID_HOME = sdkRoot;
            ANDROID_SDK_ROOT = sdkRoot;
            NDK_HOME = "${sdkRoot}/ndk/27.2.12479018";
            ANDROID_NDK_HOME = "${sdkRoot}/ndk/27.2.12479018";
            GRADLE_OPTS = "-Dorg.gradle.project.android.aapt2FromMavenOverride=${sdkRoot}/build-tools/36.0.0/aapt2";

            shellHook = ''
              echo "Moth Android shell — rustc $(rustc --version), NDK $NDK_HOME"
            '';
          };
      });
}
