{
  description = "Find, verify and deduplicate ZIP archives";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      inherit (nixpkgs) lib;
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      eachSystem = f: lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
      manifest = (lib.importTOML ./Cargo.toml).package;
    in
    {
      packages = eachSystem (pkgs: rec {
        default = zipdupes;
        zipdupes = pkgs.rustPlatform.buildRustPackage {
          pname = manifest.name;
          inherit (manifest) version;
          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./zipdupes.toml
              ./src
              ./tests
              ./LICENSE
            ];
          };
          cargoLock.lockFile = ./Cargo.lock;
          nativeBuildInputs = [ pkgs.pkg-config ];
          buildInputs = [ pkgs.sqlite ];
          checkFlags = [ "--skip=os::tests::compatible_accepts_same_owner_files" ];
          postInstall = ''
            install -Dm644 LICENSE "$out/share/licenses/zipdupes/LICENSE"
          '';
          meta = {
            description = "Find duplicate ZIP files and compare their contents";
            license = lib.licenses.mit;
            mainProgram = manifest.name;
            platforms = systems;
          };
        };
      });

      devShells = eachSystem (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [
            cargo
            rustc
            rustfmt
            clippy
            rust-analyzer
            python3
          ];
        };
      });

      checks = eachSystem (pkgs: {
        cli = pkgs.testers.testVersion {
          package = self.packages.${pkgs.stdenv.hostPlatform.system}.zipdupes;
        };
      });
    };
}
