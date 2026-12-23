# Enable Measured Boot

This guide will walk you through enabling Measured Boot on a system that
already has some form of `LUKS2` disk encryption and migrating this `LUKS2`
volume to Measured Boot.

> [!NOTE]
> We do not support filesystem level encryption via ZFS or btrfs.
>
> While you will be able to use this same basic mechanism (i.e. a managed TPM2
> policy) for unlocking filesystem level encryption, there is no integration we
> provide for it. You will have to implement this yourself.

## Check Whether Your System Supports Measured Boot

This guide requires systemd 262 or later. Check that your TPM is supported:

```console
$ sudo /run/current-system/systemd/lib/systemd/systemd-pcrlock is-supported
yes
```

If this says anything other than `yes`, you will not be able to use Lanzaboote
for Measured Boot because the TPM in your system is not supported by
systemd-pcrlock.

### Check PCR 7 Ordering

If your system has an AMD processor and is using the fTPM, a
[bug in systemd](https://github.com/systemd/systemd/issues/40381) may prevent
PCR 7 from being predicted correctly.

```console
$ sudo /run/current-system/systemd/lib/systemd/systemd-pcrlock cel 2>/dev/null | jq -r '.[] | select(.pcr == 7) | .content.event_type'
EV_EFI_VARIABLE_DRIVER_CONFIG
EV_EFI_VARIABLE_DRIVER_CONFIG
EV_EFI_VARIABLE_DRIVER_CONFIG
EV_EFI_VARIABLE_DRIVER_CONFIG
EV_EFI_VARIABLE_DRIVER_CONFIG
EV_EFI_VARIABLE_AUTHORITY
EV_SEPARATOR
EV_EFI_VARIABLE_AUTHORITY
```

If there is a `EV_EFI_VARIABLE_AUTHORITY` before the `EV_SEPARATOR`,
you will not be able to use PCR 7 for measured boot.

## Enable Measured Boot in Your Config

> [!NOTE]
> If you enable Measured Boot, the maximum allowed `configurationLimit` is 4.
> This limit is enforced by `systemd-pcrlock` [which currently won't create a
> policy for more than 8
> variants per PCR](https://github.com/systemd/systemd/issues/41526).
> (PCR 4 variants ≙ 2 boot loader variants x 4 system generation variants)

```nix
boot.lanzaboote = {
  measuredBoot = {
    enable = true;
    pcrs = [
      0
      4
      7
    ];
  };
};
```

The additional `pcrs` entries `1`, `2`, and `3` might be flaky. You'll have to try out how they behave on your hardware. See [the explanation page for measured boot](../explanation/measured-boot.md).

## Switch to the New Generation

Switch to the new generation:

```
nixos-rebuild boot
```

> [!NOTE]
> If you're using an ephemeral root, you need to persist
> `boot.lanzaboote.measuredBoot.pcrlockPolicy` and
> `boot.lanzaboote.measuredBoot.pcrlockDirectory` across reboots.

Reboot into the new generation to create the initial TPM policy:

```
reboot
```

Check that Lanzaboote created the TPM policy:

```console
$ systemctl is-active systemd-pcrlock-make-policy
active
```

If the result isn’t `active`, don’t enrol the disk yet. Run
`journalctl -b -u systemd-pcrlock-make-policy` to see what went wrong.

## Enroll the Policy

> [!CAUTION]
> Always enroll some form of recovery key or passphrase!
>
> `systemd-pcrlock` is still considered experimental by systemd. So to avoid
> data loss in the case of misconfiguration or other TPM issues, you should
> have some way to manually unlock your volume.

For an attended system like a workstation, you should enforce some kind of user
secret *in addition* to the TPM for unlocking your encrypted (root) volume.
Thus, use the option `--tpm2-with-pin=true` for systemd-cryptenroll.

```
systemd-cryptenroll \
  --tpm2-device=auto \
  --tpm2-with-pin=true \
  --tpm2-pcrlock=/var/lib/systemd/pcrlock.json \
  /dev/sdX
```

Congratulations! You are now a proud user of Measured Boot. You will not need
to re-enroll anything into your LUKS2 volume. Lanzaboote will automatically
take care of creating measurements and updating the TPM policy whenever you
update your system via `nixos-rebuild`.
