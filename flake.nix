{
  inputs = {
    systems.url = "github:nix-systems/x86_64-linux";
    flake-utils.url = "github:numtide/flake-utils";
    flake-utils.inputs.systems.follows = "systems";
    nixpkgs.url = "github:NixOS/nixpkgs/release-25.05";
    rustOverlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = inputs:
    with inputs;
    flake-utils.lib.eachDefaultSystem (system: {
      devShells = let
        overlays = [ (import inputs.rustOverlay) ];
        pkgs = import inputs.nixpkgs { inherit overlays system; };
      in {
        default = pkgs.mkShell {
          packages = with pkgs; [
            rust-bin.stable.latest.complete
            just
            hyperfine
          ];
        };
        nightly = pkgs.mkShell {
          packages = with pkgs; [
            rust-bin.nightly.latest.complete
            just
            hyperfine
          ];
        };
      };
    });
}
