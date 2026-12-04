{
  description = "eguard: Polkit authentication agent with an egui interface";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
      cargo = builtins.fromTOML (builtins.readFile ./Cargo.toml);

      eguard =
        pkgs:
        pkgs.rustPlatform.buildRustPackage {
          pname = "eguard";
          inherit (cargo.package) version;
          src = pkgs.lib.cleanSource ./.;
          cargoLock.lockFile = ./Cargo.lock;

          nativeBuildInputs = [ pkgs.pkg-config ];
          buildInputs = [ pkgs.systemd ];

          # winit and glow dlopen these at runtime, so they never show up as NEEDED.
          postFixup = ''
            patchelf --add-rpath ${
              pkgs.lib.makeLibraryPath (
                with pkgs;
                [
                  libGL
                  libxkbcommon
                  wayland
                  xorg.libX11
                  xorg.libXcursor
                  xorg.libXi
                  xorg.libXrandr
                ]
              )
            } $out/bin/eguard
          '';

          postInstall = ''
            install -Dm644 packaging/systemd/eguard.service -t $out/lib/systemd/user
            substituteInPlace $out/lib/systemd/user/eguard.service \
              --replace-fail /usr/bin/eguard $out/bin/eguard
          '';

          meta = {
            description = "Polkit authentication agent with an egui interface";
            homepage = "https://github.com/AttilioGreco/eguard";
            license = with pkgs.lib.licenses; [
              mit
              gpl3Plus
            ];
            mainProgram = "eguard";
            platforms = systems;
          };
        };
    in
    {
      packages = forAll (pkgs: {
        default = eguard pkgs;
        eguard = eguard pkgs;
      });
      overlays.default = final: _: { eguard = eguard final; };
    };
}
