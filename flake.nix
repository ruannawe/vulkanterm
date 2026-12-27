{
  description = "Wayland terminal rendered with Vulkan";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      pkgs = nixpkgs.legacyPackages.x86_64-linux;
      inherit (pkgs) lib;
    in
    {
      packages.x86_64-linux.default = pkgs.rustPlatform.buildRustPackage {
        pname = "vulkanterm";
        version = (lib.importTOML ./Cargo.toml).workspace.package.version;
        src = lib.fileset.toSource {
          root = ./.;
          fileset = lib.fileset.unions [
            ./Cargo.toml ./Cargo.lock ./crates ./vendor ./packaging ./LICENSE-MIT ./LICENSE-APACHE
          ];
        };
        cargoLock.lockFile = ./Cargo.lock;
        nativeBuildInputs = [ pkgs.pkg-config pkgs.glslang ];
        buildInputs = [ pkgs.wayland pkgs.libxkbcommon ];
        cargoBuildFlags = [ "-p" "vulkanterm" ];
        cargoTestFlags = [ "-p" "vulkanterm" "--test" "startup" ];
        installPhase = ''
          runHook preInstall
          CARGO_TARGET_DIR=target/${pkgs.stdenv.hostPlatform.rust.cargoShortTarget} sh packaging/install.sh $out
          runHook postInstall
        '';
        # The Vulkan loader is opened dynamically.
        postFixup = ''
          patchelf --add-rpath ${lib.makeLibraryPath [ pkgs.vulkan-loader ]} $out/bin/vulkanterm
        '';
        meta = {
          description = "Wayland terminal rendered with Vulkan";
          homepage = "https://github.com/ruannawe/vulkanterm";
          license = with lib.licenses; [ mit asl20 ];
          mainProgram = "vulkanterm";
          platforms = [ "x86_64-linux" ];
        };
      };
    };
}
