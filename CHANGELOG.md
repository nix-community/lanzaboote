# Changelog

## Unreleased

### Changed

- Measured Boot now requires every selected PCR in the policy by default.
  Use systemd 262 or later and set `boot.lanzaboote.measuredBoot.pcrs`, or
  set `boot.lanzaboote.measuredBoot.strict = false;` for the previous behaviour.
- When first enabling Measured Boot, reboot to create the TPM policy before
  enrolling it. Rebuilds still update an existing policy immediately.
- The Measured Boot integration now supports locking against PCR4 throughout
  consecutive bootloader updates without rebooting, improving the handling
  added in `1.2.0`.
- With Measured Boot, Lanzaboote now copies the pcrlock boot credential to
  each extra ESP. All configured ESPs must be mounted and systemd must use
  the primary ESP as its boot partition.

### Fixed

- `boot.lanzaboote.autoEnrollKeys` now also places the keys on the ESPs in
  `boot.lanzaboote.extraEfiSysMountPoints`, including ESPs that are added later.

## 1.2.0

### Changed

- The Measured Boot integration now supports locking against PCR4 throughout a
  bootloader update. Previously a bootloader update was not covered by the
  generated TPM policies and caused PCR4 to be dropped from the policy.
  Users are expected to reboot between two consecutive bootloader updates.
  Because of an implementational limitation in systemd-pcrlock[1], this change
  reduces the maximum number of NixOS generations one can use with this
  Measured Boot integration from `8` to `4`.
- Starting with systemd v263, the restriction on the configurationLimit when
  using Measured Boot is removed. When your systemd is running at least systemd
  v263, you can have as many generations as fit on your ESP and your TPM.
  The limit in the TPM is now in the tens of thousands so most likely your ESP
  will be the limiting factor.

[1]: https://github.com/systemd/systemd/issues/41526

## 1.1.0

### Added

- Added support for Measured Boot via `systemd-pcrlock`. Refer to the [Measured
  Boot guide](https://nix-community.github.io/lanzaboote/how-to-guides/enable-measured-boot.html)
  to get started using this.
- Added boot counting support via `boot.lanzaboote.bootCounting.*`.
- Exposed the NixOS module as default module of the flake.

### Changed

- The kernel and initrd are now only loaded once from the ESP. Previously, they
  were loaded once for checking their hash and then another time for loading.
- We now measure the kernel and initrd the same way as `systemd-stub`, allowing
  to pre-compute PCR values.
- Temporary files will not be placed in `/` anymore.

### Removed

- Removed support for features that depended on whether Secure Boot was enabled
  in the Lanzaboote stub. This was done so that users can leverage Measured
  Boot without requiring Secure Boot.
- We don't set `boot.bootspec.enable` anymore, because this option was removed
  from NixOS.
- Kernels and initrds with mismatched hash values will now be rejected
  regardless of the Secure Boot state. Previously, they were only rejected if
  Secure Boot was enabled.

## 1.0.0

### Added

- You can now use Lanzaboote completely without flakes or flake-compat,
  explicitly controlling all dependencies:

  ```nix
  system = builtins.currentSystem;
  pkgs = import sources.nixpkgs { inherit system; };

  lanzaboote = import sources.lanzaboote {
    inherit system pkgs;
    rust-overlay = sources.rust-overlay;
    crane = import sources.crane { inherit pkgs; };
  };
  ```

  However, this is optional. You can also just provide an empty attrset `{ }`
  and rely on the versions of the dependencies we have pinned.
- Added the option `boot.lanzaboote.autoGenerateKeys.enable` which allows you
  to automatically generate Secure Boot keys in a systemd service if they do
  not exist yet. Please read the
  [docs](https://nix-community.github.io/lanzaboote/) for more info.
- Added the options `boot.lanzaboote.autoEnrollKeys.*` which allow you to
  automatically enroll your Secure Boot keys into the firmware. A systemd
  service prepares everything and `systemd-boot` finally enrolls the keys on
  the next boot. Please read the
  [docs](https://nix-community.github.io/lanzaboote/) for more info.
- Added the option `boot.lanzaboote.allowUnsigned` which enables installing
  unsigned artifacts to the ESP. This is useful for automatic provisioning of
  systems with Secure Boot.
- Added support for multiple ESPs. You can configure additional ESPs that you
  want Lanzaboote to install boot artifacts to via
  `boot.lanzaboote.extraEfiSysMountPoints = [ "/boot2" ];`:

### Changed

- Changed the non-flakes Nix interface of Lanzaboote. Now needs to be called
  with an argument: `lanzaboote = import sources.lanzaboote { };`.
- `boot.lanzaboote.pkiBundle` now uses the type `externalPath` and thus cannot
  point to Nix Store paths anymore.

### Removed

- Removed the internal option `boot.lanzaboote.enrollKeys` that was only
  intended for testing without replacement.

## 0.4.3

### Added

- Added `boot.lanzaboote.sortKey` option. This can be used to add a custom
  `sort-key` to your boot entries.
