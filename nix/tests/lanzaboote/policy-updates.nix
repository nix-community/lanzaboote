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
      # Start with an empty secondary ESP on each boot.
      fileSystems."/boot2" = {
        device = "tmpfs";
        fsType = "tmpfs";
      };
      boot.lanzaboote = {
        configurationLimit = 4;
        extraEfiSysMountPoints = [ "/boot2" ];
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
      import json

      policy = "/var/lib/systemd/pcrlock.json"
      unit = "systemd-pcrlock-make-policy.service"
      install = "${nodes.machine.boot.loader.external.installHook}"
      credential = "loader/credentials/pcrlock.*.cred"
      compare = f"cmp /boot/{credential} /boot2/{credential}"

      with subtest("Leave initial policy creation to the first measured boot"):
        machine.wait_for_unit("multi-user.target")
        machine.succeed(f"test ! -e {policy}")
        machine.succeed(install)
        machine.succeed(f"test ! -e {policy}")

        # Both signed images must match the one measurement saved per generation.
        component = machine.succeed("cat /var/lib/pcrlock.d/635-lanzaboote.pcrlock.d/1.pcrlock")
        for esp in ("/boot", "/boot2"):
          image = f"{esp}/EFI/Linux/nixos-generation-1-*.efi"
          measured = machine.succeed(f"${nodes.machine.systemd.package}/lib/systemd/systemd-pcrlock lock-pe {image}")
          t.assertEqual(json.loads(measured), json.loads(component), esp)

        machine.reboot()
        machine.wait_for_unit("multi-user.target")
        machine.succeed(f"systemctl start {unit}")
        machine.succeed(f"jq -e '([.pcrValues[].pcr] | unique) == [4,7]' {policy}")
        machine.succeed(compare)

      with subtest("Repair a missing secondary credential on an unchanged policy"):
        original = machine.succeed(f"sha256sum {policy}")
        machine.succeed(f"mv /boot2/{credential} /run/old.cred")
        machine.succeed(install)
        t.assertEqual(machine.succeed(f"sha256sum {policy}"), original)
        machine.succeed(compare)

      with subtest("Fail if the primary credential is missing"):
        machine.succeed(f"mv /boot/{credential} /run/")
        t.assertIn("No boot credential matches", machine.fail(f"{install} 2>&1"))
        machine.succeed("mv /run/pcrlock.*.cred /boot/loader/credentials/")
        machine.succeed(compare)

      with subtest("Refuse to drop PCR 7 by default"):
        original = machine.succeed(f"sha256sum {policy}")

        # The installer recreates the PCR 4 files, but not the description of
        # the Secure Boot policy. Without it, systemd-pcrlock would omit PCR 7.
        machine.succeed("mv /var/lib/pcrlock.d/240-secureboot-policy.pcrlock.d/generated.pcrlock /run/systemd/")
        error = "PCRs dropped from protection mask: 7"
        t.assertIn(error, machine.fail(f"{install} 2>&1"))
        t.assertEqual(machine.succeed(f"sha256sum {policy}"), original)

        machine.fail(f"systemctl restart {unit}")
        t.assertIn(error, machine.succeed(f"journalctl -b -u {unit} --no-pager"))
        t.assertEqual(machine.succeed(f"sha256sum {policy}"), original)

      with subtest("Reject an unmounted extra ESP before installing any files"):
        machine.succeed("umount /boot2")
        t.assertIn("Expected a mounted ESP at /boot2", machine.fail(f"{install} 2>&1"))
        machine.succeed("test ! -e /boot2/EFI")
    '';
}
