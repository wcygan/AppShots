{
  description = "AppShots — Offline macOS capture utility with Lean 4 / Aeneas verification";

  inputs = {
    aeneas.url = "github:AeneasVerif/aeneas/ab0f2177190919e93e9ad19ede397c239ab229eb";
  };

  outputs = { self, aeneas }:
    let
      system = "aarch64-darwin";
      aeneasPkgs = aeneas.packages.${system};
      pkgs = aeneas.inputs.charon.inputs.nixpkgs.legacyPackages.${system};
    in
    {
      packages.${system} = {
        charon = aeneasPkgs.charon;
        aeneas = aeneasPkgs.aeneas;
      };

      devShells.${system}.default = pkgs.mkShell {
        packages = [
          aeneasPkgs.charon
          aeneasPkgs.aeneas
        ];
      };
    };
}
