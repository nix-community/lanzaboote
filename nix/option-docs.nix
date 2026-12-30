{
  pkgs,
  nixosModules,
}:

let
  eval = pkgs.lib.evalModules {
    modules = [
      (
        { lib, ... }:
        {
          config._module.args.pkgs = pkgs;
          imports = [
            lib.types.noCheckForDocsModule
            # Needed for the assertions from the repart module.
            "${pkgs.path}/nixos/modules/misc/assertions.nix"
          ]
          ++ builtins.attrValues nixosModules;
        }
      )
    ];
  };
  optionsDoc = pkgs.nixosOptionsDoc {
    # NixOS documents the specialisation option that we extend.
    options.boot.lanzaboote = eval.options.boot.lanzaboote;
  };
in
optionsDoc.optionsCommonMark
