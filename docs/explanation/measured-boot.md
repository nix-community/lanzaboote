# Measured Boot

Lanzaboote supports Measured Boot by creating a TPM2 policy via
`systemd-pcrlock` that can be used to seal a secret (e.g. your LUKS2 key)
inside a TPM to an expected state of your system.

Most importantly, you can use this to improve the security of your LUKS2 volume
encryption. It will only allow the volume to be unlocked if your system is in
an expected state. You can use this fully unattended by only relying on the
policy or in combination with a user-provided PIN.

## Supported PCRs

We believe that these are the most important and usable PCRs to achieve a
secure system.

- 0
- 1
- 2
- 3
- 4
- 7

See the
[UAPI.7](https://uapi-group.org/specifications/specs/linux_tpm_pcr_registry/)
spec for a full explanation of what is measured into each PCR.

## Why Lanzaboote requires every selected PCR

If a policy leaves out a PCR, a change to that PCR alone will no longer
stop the TPM from releasing the disk key.

To predict which PCR values to allow on the next boot, `systemd-pcrlock`
compares the boot event log with the values in the TPM and the descriptions
of expected events in `.pcrlock` files. It normally drops a PCR if replaying
the log gives a different value, an event has no matching description, or
an expected event is missing.

By default, Lanzaboote refuses to create or replace the policy in that case.
For example, during automatic enrolment the installer may have recorded a
different boot image from the one currently running. Booting the installed
image lets `autoCryptenroll` retry without giving up the check on PCR 4.

## Boot Loader and Lanzaboote Measurements

The most important measurement for Lanzaboote is PCR 4. It covers the boot
loader and the Lanzaboote stub. We leverage the same idea that we use for
Secure Boot: only the stub needs to be covered because we check the hash of all
other included components from the stub. We therefore cover the initrd, the
kernel, and the cmdline which is included in the stub itself. Thus, by
including PCR 4 in our policy we cover the entire boot chain after the firmware
has booted.
