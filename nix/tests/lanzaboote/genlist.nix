{ pkgs, ... }: {

  name = "lanzaboote-genlist";

  nodes.machine = {
    imports = [ ./common/lanzaboote.nix ];
    config = {
      lanzabooteTest.genlistMode = true;
    };
  };
  testScript =
    { nodes, ... }:
    (import ./common/image-helper.nix { inherit (nodes) machine; })
    + ''
      machine.succeed("bootctl list --json=short | ${pkgs.jq}/bin/jq -e '.[] | select(.title | test(\"initial\"))'")
    '';
}
