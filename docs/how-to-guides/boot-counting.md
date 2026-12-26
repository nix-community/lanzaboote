# Enable Boot Counting

Boot counting lets `systemd-boot` fall back to another boot entry when a new one
repeatedly fails to boot. This is part of systemd's [Automatic Boot
Assessment](https://systemd.io/AUTOMATIC_BOOT_ASSESSMENT/).

## Enable Boot Counting in Your Config

Set the number of attempts that a new boot entry gets:

```nix
boot.lanzaboote.bootCounting.initialTries = 2;
```

The default is `0`, which disables boot counting. The installer uses one value
for all entries that it writes, including specialisations, so set it in your
main configuration.

Then switch to the new generation:

```
nixos-rebuild boot
```

> [!NOTE]
> Only newly installed boot entries get a counter. Entries that are already
> fully installed on the ESP are not rewritten, so changing this option does not
> add, reset or remove counters on them.

## Choose When a Boot Is Successful

A boot is successful when systemd reaches `boot-complete.target`. To make the
target wait for `multi-user.target`, order it after that target:

```nix
systemd.targets.boot-complete.after = [ "multi-user.target" ];
```

To add your own check, create a service that `boot-complete.target` requires. If
the service fails, the target is not reached:

```nix
systemd.services.boot-check = {
  requiredBy = [ "boot-complete.target" ];
  before = [ "boot-complete.target" ];
  serviceConfig.Type = "oneshot";
  script = ''
    # Exit with a non-zero status if the boot is not good.
  '';
};
```

## What Happens During a Boot

Lanzaboote stores the counter in the file name of the boot entry in `EFI/Linux`
on the ESP. A new entry ends in `+2.efi` when `initialTries` is `2`. The first
number counts the tries that are left. The second number, which `systemd-boot`
adds, counts the tries that were made.

Before it boots such an entry, `systemd-boot` renames the file, for example from
`+2.efi` to `+1-1.efi`.

- **Successful boot:** `systemd-bless-boot.service` runs after
  `boot-complete.target` and removes the counter from the file name. The entry
  is now "good" and is not counted anymore.
- **Failed boot:** the counter stays. After two failed boots, the file ends in
  `+0-2.efi`. The entry is now "bad", and `systemd-boot` picks another entry as
  long as one is left that is not bad.

> [!NOTE]
> A failed check does not reboot the machine. The next attempt happens on the
> next boot. To reboot when a particular service fails, see
> [`FailureAction=`](https://www.freedesktop.org/software/systemd/man/latest/systemd.unit.html#FailureAction=)
> in `systemd.unit(5)`.

The installer does not look at the counters when it applies
`boot.lanzaboote.configurationLimit`. It keeps the newest generations and the
`boot.lanzaboote.protectedSystem`, which is the booted system by default.

## Check the State

Show the state of the entry that you booted:

```console
$ sudo /run/current-system/systemd/lib/systemd/systemd-bless-boot status
```

It prints one of these values:

| Value           | Meaning                                                    |
| --------------- | ---------------------------------------------------------- |
| `indeterminate` | The entry is counted and not yet marked as good or bad.    |
| `good`          | The entry was marked as good during this boot.             |
| `bad`           | The entry was marked as bad during this boot.              |
| `clean`         | Boot counting is not in effect, e.g. already marked good.  |
| `dirty`         | You booted an entry that had no tries left.                |

To see the counters of all entries, list the files on the ESP. Replace `/boot`
if your ESP is mounted elsewhere:

```console
$ sudo ls /boot/EFI/Linux
```

If the current boot is good but was not marked as such, you can do it manually:

```console
$ sudo /run/current-system/systemd/lib/systemd/systemd-bless-boot good
```

See
[`systemd-bless-boot.service(8)`](https://www.freedesktop.org/software/systemd/man/latest/systemd-bless-boot.service.html)
for details.
