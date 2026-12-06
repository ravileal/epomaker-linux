{
  description = "EPOMAKER keyboard configuration tools for Linux (CLI + GUI)";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = import nixpkgs { inherit system; };
        version = "0.1.0";

        commonNativeBuildInputs = with pkgs; [ pkg-config ];
        commonBuildInputs = with pkgs; [
          udev
        ];

        guiBuildInputs = with pkgs; [
          udev
          pipewire
          libpulseaudio
          libxkbcommon
          wayland
          mesa
          libGL
          xorg.libX11
          xorg.libXcursor
          xorg.libXi
          xorg.libXrandr
          xorg.libXinerama
        ];
      in
      {
        packages = {
          epomaker = pkgs.rustPlatform.buildRustPackage {
            pname = "epomaker";
            inherit version;
            src = ./.;
            cargoLock.lockFile = ./Cargo.lock;
            cargoBuildFlags = [ "-p" "epomaker-cli" ];
            cargoTestFlags = [ "-p" "epomaker-cli" ];
            nativeBuildInputs = commonNativeBuildInputs;
            buildInputs = commonBuildInputs;
            # Tests may require hardware / udev access; keep the flake simple.
            doCheck = false;

            meta = with pkgs.lib; {
              description = "CLI tool for configuring Epomaker keyboards on Linux";
              homepage = "https://github.com/ravileal/epomaker-linux";
              license = licenses.mit;
              mainProgram = "epomaker";
              platforms = platforms.linux;
            };
          };

          epomaker-gui = pkgs.rustPlatform.buildRustPackage {
            pname = "epomaker-gui";
            inherit version;
            src = ./.;
            cargoLock.lockFile = ./Cargo.lock;
            cargoBuildFlags = [ "-p" "epomaker-gui" ];
            cargoTestFlags = [ "-p" "epomaker-gui" ];
            nativeBuildInputs = commonNativeBuildInputs ++ [ pkgs.makeWrapper ];
            buildInputs = guiBuildInputs;
            # Tests may require hardware / display access; keep the flake simple.
            doCheck = false;

            postInstall = ''
              install -Dm644 packaging/epomaker-gui.desktop $out/share/applications/epomaker-gui.desktop
              install -Dm644 packaging/epomaker-gui.svg $out/share/icons/hicolor/scalable/apps/epomaker-gui.svg
              install -Dm644 packaging/epomaker-gui.metainfo.xml $out/share/metainfo/io.github.ravileal.epomaker-linux.metainfo.xml
            '';

            postFixup = ''
              wrapProgram $out/bin/epomaker-gui \
                --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath guiBuildInputs}
            '';

            meta = with pkgs.lib; {
              description = "GUI tool for configuring Epomaker keyboards on Linux";
              homepage = "https://github.com/ravileal/epomaker-linux";
              license = licenses.mit;
              mainProgram = "epomaker-gui";
              platforms = platforms.linux;
            };
          };

          default = self.packages.${system}.epomaker;
        };

        apps = {
          epomaker = flake-utils.lib.mkApp {
            drv = self.packages.${system}.epomaker;
          };
          epomaker-gui = flake-utils.lib.mkApp {
            drv = self.packages.${system}.epomaker-gui;
          };
          default = self.apps.${system}.epomaker;
        };
      });
}
