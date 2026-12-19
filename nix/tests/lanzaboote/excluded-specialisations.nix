{
  name = "lanzaboote-excluded-specialisations";

  nodes.machine =
    { lib, pkgs, ... }:
    {
      imports = [ ./common/lanzaboote.nix ];
      virtualisation.tpm.enable = true;
      lanzabooteTest.persistentRoot = true;
      image.repart.partitions.root.repartConfig.SizeMinBytes = lib.mkForce "128M";
      system.switch.enable = true;
      environment.systemPackages = [
        pkgs.cryptsetup
        pkgs.jq
      ];
      boot.kernelModules = [ "loop" ];
      boot.lanzaboote = {
        configurationLimit = 4;
        measuredBoot = {
          enable = true;
          pcrs = [
            4
            7
          ];
          excludedSpecialisations = [ "rescue" ];
        };
      };
      specialisation.rescue.configuration.boot.kernelParams = [ "test.rescue=1" ];
    };

  testScript =
    { nodes, ... }:
    (import ./common/image-helper.nix { inherit (nodes) machine; })
    + ''
      policy = "/var/lib/systemd/pcrlock.json"
      unit = "systemd-pcrlock-make-policy.service"
      # Nixpkgs loads cryptsetup token plugins via the dynamic linker.
      probe = ("LD_LIBRARY_PATH=/run/current-system/systemd/lib/cryptsetup "
               "cryptsetup open --test-passphrase --token-only --token-id=0 /var/probe")

      machine.wait_for_unit("multi-user.target")
      machine.succeed("${nodes.machine.boot.loader.external.installHook}")
      machine.reboot()

      with subtest("Unlock a LUKS volume with the managed policy"):
        machine.wait_for_unit(unit)
        machine.succeed(f"jq -e '([.pcrValues[].pcr] | unique) == [4,7]' {policy}")
        original = machine.succeed(f"sha256sum {policy}")
        machine.succeed("umask 077; truncate -s 32M /var/probe; head -c 32 /dev/urandom >/run/key")
        machine.succeed("cryptsetup luksFormat --batch-mode --pbkdf pbkdf2 --key-file=/run/key /var/probe")
        machine.succeed("systemd-cryptenroll --unlock-key-file=/run/key --tpm2-device=auto "
                        f"--tpm2-pcrs= --tpm2-pcrlock={policy} /var/probe")
        machine.succeed(probe)
        machine.succeed("bootctl set-oneshot $(basename /boot/EFI/Linux/*-specialisation-rescue-*.efi)")
        machine.reboot()

      with subtest("Rescue boots under Secure Boot but cannot unlock the volume"):
        machine.wait_for_unit("multi-user.target")
        t.assertIn("Secure Boot: enabled (user)", machine.succeed("bootctl status"))
        t.assertIn("test.rescue=1", machine.succeed("cat /proc/cmdline"))
        t.assertIn("TPM policy does not match", machine.fail(probe + " 2>&1"))
        t.assertEqual(machine.succeed(f"systemctl show -p ActiveState --value {unit}").strip(), "inactive")
        t.assertEqual(machine.succeed(f"sha256sum {policy}"), original)
        machine.reboot()

      with subtest("The ordinary boot can still unlock the volume"):
        machine.wait_for_unit(unit)
        machine.succeed(probe)
    '';
}
