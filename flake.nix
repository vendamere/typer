{
  description = "Rust dev shell";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    devshell.url = "github:numtide/devshell";
    rust-overlay.url = "github:oxalica/rust-overlay";

    # Kept so `nix (develop|shell)` works on older Nix without the flakes UX,
    # and so tooling that expects `default.nix` can `flake-compat` into this flake.
    flake-compat = {
      url = "github:edolstra/flake-compat";
      flake = false;
    };
  };

  outputs =
    { flake-utils
    , devshell
    , rust-overlay
    , nixpkgs
    , ...
    }:
    flake-utils.lib.eachDefaultSystem (
      system:
      let
        # ── CHANGE ME ─────────────────────────────────────────────────────
        projectName = "typer";
        # ──────────────────────────────────────────────────────────────────

        pkgs = import nixpkgs {
          inherit system;
          config.allowUnfree = true;
          overlays = [
            devshell.overlays.default
            rust-overlay.overlays.default
            # Pin Claude Code (used by devshell.toml) to the release described
            # by ./claude-code-manifest.json. To bump, re-fetch it:
            #   curl -fsSL https://downloads.claude.ai/claude-code-releases/<ver>/manifest.zst.json -o claude-code-manifest.json
            (final: prev: {
              claude-code = prev.claude-code.override {
                manifest = prev.lib.importJSON ./claude-code-manifest.json;
              };
            })
          ];
        };
        lib = pkgs.lib;

        # Pin the toolchain via rust-overlay. Swap `stable.latest` for a
        # channel (`beta`, `nightly`) or a version ("1.82.0"), or read a
        # rust-toolchain.toml with `pkgs.rust-bin.fromRustupToolchainFile`.
        rustToolchain = pkgs.rust-bin.stable.latest.default.override {
          extensions = [ "rust-src" "rust-analyzer" "clippy" ];
          # typer-ui compiles to WebAssembly (Leptos CSR, built by trunk).
          targets = [ "wasm32-unknown-unknown" ];
        };

        # wasm-bindgen-cli must match the `wasm-bindgen` crate version exactly;
        # the crate is pinned to the same version in the workspace Cargo.toml.
        wasmBindgenCli = pkgs.wasm-bindgen-cli_0_2_130;

        # macOS only: give Rust a self-contained C toolchain + SDK so linking
        # and cc-rs/bindgen build scripts never depend on the Xcode Command
        # Line Tools (which macOS upgrades silently remove). `stdenv.cc` is
        # Nix's wrapped clang (compiler + linker); `darwin.cctools` supplies
        # ar/ranlib; `apple-sdk` is the system SDK that `-lSystem`/frameworks
        # link against; `libiconv` covers the `-liconv` rustc emits on macOS.
        darwinPackages = lib.optionals pkgs.stdenv.isDarwin [
          pkgs.stdenv.cc
          pkgs.darwin.cctools
          pkgs.apple-sdk
          pkgs.libiconv
        ];
        # Point rustc/clang at the Nix SDK instead of shelling out to `xcrun`
        # (which needs Xcode) to locate it — keeps builds fully hermetic.
        darwinEnv = lib.optionals pkgs.stdenv.isDarwin [
          { name = "LIBRARY_PATH"; value = "${pkgs.libiconv}/lib"; }
          { name = "SDKROOT"; value = "${pkgs.apple-sdk}/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"; }
          { name = "DEVELOPER_DIR"; value = "${pkgs.apple-sdk}"; }
        ];

        # A browser for typer-ui's DOM tests (`just test-ui`). Chrome and chromedriver have to
        # match, so both come from the pinned nixpkgs rather than from the installed Chrome.
        hasBrowser = lib.meta.availableOn pkgs.stdenv.hostPlatform pkgs.google-chrome;
        browserPackages = lib.optionals hasBrowser [ pkgs.chromedriver ];
        browserEnv = lib.optionals hasBrowser [
          { name = "CHROMEDRIVER"; value = lib.getExe pkgs.chromedriver; }
          {
            name = "WASM_BINDGEN_TEST_WEBDRIVER_JSON";
            value = "${pkgs.writeText "webdriver.json" (builtins.toJSON {
              "goog:chromeOptions".binary = lib.getExe pkgs.google-chrome;
            })}";
          }
        ];

        motd = ''
          {118}{bold}$(${pkgs.figlet}/bin/figlet -c -n -f larry3d "${projectName}"){reset}
          $(${pkgs.just}/bin/just --justfile "$PRJ_ROOT/justfile" --list --list-heading $'Project commands (just <recipe>):\n')
        '';
      in
      {
        devShells.default = pkgs.devshell.mkShell {
          # devshell.toml holds project-local packages/env (e.g. claude-code,
          # RUST_BACKTRACE); this flake holds the toolchain and cross-machine bits.
          # Project commands live in ./justfile so they also work without Nix.
          imports = [ (pkgs.devshell.importTOML ./devshell.toml) ];
          env = darwinEnv ++ browserEnv;
          packages = [
            rustToolchain
            pkgs.cargo-watch
            pkgs.cargo-edit
            pkgs.cargo-nextest
            pkgs.trunk
            wasmBindgenCli
            pkgs.binaryen # wasm-opt, used by trunk for release builds
            pkgs.cargo-tauri
            pkgs.just
            pkgs.gh
          ] ++ darwinPackages ++ browserPackages;
          devshell.motd = lib.mkForce motd;
        };

        formatter = pkgs.nixfmt-rfc-style;
      }
    );
}
