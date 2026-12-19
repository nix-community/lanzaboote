{
  name = "lanzaboote-policy-updates";

  nodes.machine =
    { lib, pkgs, ... }:
    {
      imports = [ ./common/lanzaboote.nix ];
      virtualisation.tpm.enable = true;
      lanzabooteTest.persistentRoot = true;
      system.switch.enable = true;
      environment.systemPackages = [ pkgs.jq ];
      boot.lanzaboote = {
        configurationLimit = 4;
        measuredBoot = {
          enable = true;
          pcrs = [
            4
            7
          ];
        };
      };

      # Model a running generation that has not yet enabled Measured Boot.
      # Start the policy service explicitly after installing the boot entries.
      systemd.services.systemd-pcrlock-make-policy.wantedBy = lib.mkForce [ ];
    };

  testScript =
    { nodes, ... }:
    (import ./common/image-helper.nix { inherit (nodes) machine; })
    + ''
      policy = "/var/lib/systemd/pcrlock.json"
      unit = "systemd-pcrlock-make-policy.service"
      install = "${nodes.machine.boot.loader.external.installHook}"

      with subtest("Leave initial policy creation to the first measured boot"):
        machine.wait_for_unit("multi-user.target")
        machine.succeed(f"test ! -e {policy}")
        machine.succeed(install)
        machine.succeed(f"test ! -e {policy}")
        machine.reboot()
        machine.wait_for_unit("multi-user.target")
        machine.succeed(f"systemctl start {unit}")
        machine.succeed(f"jq -e '([.pcrValues[].pcr] | unique) == [4,7]' {policy}")
    '';
}
