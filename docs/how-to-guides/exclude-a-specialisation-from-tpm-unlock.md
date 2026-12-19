# Exclude a Specialisation from TPM Unlock

You can prevent selected NixOS specialisations from using the TPM to
unlock your disk. Lanzaboote still signs and installs their boot entries,
so you can boot them with Secure Boot enabled.

Before you start, [enable Measured Boot](enable-measured-boot.md) and
check that you have a working passphrase or recovery key.

1. Check that `boot.lanzaboote.measuredBoot.pcrs` includes `4`. This is
   how the TPM distinguishes boot images.
2. In your system configuration, list the exact names of the specialisations
   to exclude. For example, to exclude a specialisation named `rescue`:

   ```nix
   boot.lanzaboote.measuredBoot.excludedSpecialisations = [ "rescue" ];
   ```

3. Run `nixos-rebuild boot` from your ordinary system. The exclusions apply
   to every installed generation.
4. Boot an excluded specialisation from the new generation. Check that
   you need your passphrase or recovery key to unlock the disk. Boot the
   ordinary entry again and check that TPM unlock still works.

> [!WARNING]
> Running the installer from an older generation without these exclusions
> can restore TPM unlock for the excluded entries. If you use
> `autoCryptenroll`, persist `/var/lib/auto-cryptenroll` so an older boot
> does not repeat enrolment. After a rollback, repeat steps 3 and 4 with
> your exclusions in place before relying on them.

This only affects Lanzaboote’s TPM policy. If the disk still unlocks
automatically, check for other enrolled keys or unlock methods.
