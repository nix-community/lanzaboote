use std::{
    ffi::OsString,
    fs::{self, File},
    io::{Read, Seek, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, bail, ensure};
use nix::unistd::syncfs;
use tempfile::NamedTempFile;

pub struct PcrlockPaths {
    /// The directory containing the Lanzaboote `.pclock` config files for systemd-pcrlock.
    pcrlock: PathBuf,
    lanzaboote: PathBuf,
    bootloader: PathBuf,
}

impl PcrlockPaths {
    pub fn new(pcrlock: impl AsRef<Path>) -> Self {
        let pcrlock = pcrlock.as_ref().to_path_buf();
        Self {
            pcrlock: pcrlock.clone(),
            lanzaboote: pcrlock.join("635-lanzaboote.pcrlock.d"),
            bootloader: pcrlock.join("630-bootloader.pcrlock.d"),
        }
    }

    pub fn lanzaboote(&self) -> &Path {
        &self.lanzaboote
    }

    pub fn bootloader(&self) -> &Path {
        &self.bootloader
    }

    /// Return the path to a pcrlock measurement file inside the pcrlock directory for Lanzaboote.
    pub fn bootloader_measurement(&self, name: impl AsRef<str>) -> PathBuf {
        self.bootloader.join(format!("{}.pcrlock", name.as_ref()))
    }

    /// Return the path to a pcrlock measurement file inside the pcrlock directory for Lanzaboote.
    pub fn lanzaboote_measurement(&self, name: impl AsRef<str>) -> PathBuf {
        self.lanzaboote.join(format!("{}.pcrlock", name.as_ref()))
    }

    /// Return all pcrlock paths.
    ///
    /// This is useful for including the leading directories in the GC roots.
    pub fn iter(&self) -> std::array::IntoIter<&PathBuf, 3> {
        [&self.pcrlock, &self.lanzaboote, &self.bootloader].into_iter()
    }
}

/// Lock a PE binary with systemd-pcrlock and write the pcrlock component.
///
/// This calls `systemd-pcrlock lock-pe` and writes the component to `pcrlock_component`.
pub fn lock_pe(binary_path: impl AsRef<Path>, pcrlock_component: impl AsRef<Path>) -> Result<()> {
    let status = Command::new("systemd-pcrlock")
        .arg("lock-pe")
        .arg(binary_path.as_ref())
        .arg("--pcrlock")
        .arg(pcrlock_component.as_ref())
        .status()
        .context("Failed to run systemd-pcrlock. Most likely, the binary is not on PATH")?;
    if !status.success() {
        bail!(
            "Failed to lock PE binary {} via systemd-pcrlock and write pcrlock component to {}",
            binary_path.as_ref().display(),
            pcrlock_component.as_ref().display()
        );
    }

    Ok(())
}

/// Lock a PE binary with systemd-pcrlock and write the pcrlock component.
///
/// Same as [`lock_pe`], except that the PE binary is fed to `systemd-pcrlock lock-pe` on stdin
/// instead of being read by it from a path.
pub fn lock_pe_from_bytes(
    data: impl AsRef<[u8]>,
    pcrlock_component: impl AsRef<Path>,
) -> Result<()> {
    let mut child = Command::new("systemd-pcrlock")
        .arg("lock-pe")
        .arg("--pcrlock")
        .arg(pcrlock_component.as_ref())
        .stdin(Stdio::piped())
        .spawn()
        .context("Failed to run systemd-pcrlock. Most likely, the binary is not on PATH")?;

    let written = child
        .stdin
        .as_mut()
        .expect("stdin should be piped")
        .write_all(data.as_ref());

    let status = child
        .wait()
        .context("Failed to wait for systemd-pcrlock to exit")?;

    if !status.success() {
        bail!(
            "Failed to lock PE from stdin via systemd-pcrlock and write pcrlock component to {}",
            pcrlock_component.as_ref().display()
        );
    }
    written.context("Failed to write to stdin of systemd-pcrlock")?;

    Ok(())
}

/// Check every mount before installing a generation or updating the TPM.
pub fn check_esps(primary: &Path, extra: &[PathBuf]) -> Result<()> {
    for esp in std::iter::once(primary).chain(extra.iter().map(PathBuf::as_path)) {
        let status = Command::new("mountpoint")
            .args(["-q", "--"])
            .arg(esp)
            .status()
            .context("Failed to run mountpoint")?;
        ensure!(
            status.success(),
            "Expected a mounted ESP at {}",
            esp.display()
        );
    }

    let boot = Command::new("bootctl")
        .arg("--print-boot-path")
        .output()
        .context("Failed to run bootctl")?;
    ensure!(
        boot.status.success(),
        "Failed to determine the boot partition"
    );
    let boot = fs::metadata(std::str::from_utf8(&boot.stdout)?.trim_end_matches('\n'))?;
    let esp = fs::metadata(primary)?;
    ensure!(
        (boot.dev(), boot.ino()) == (esp.dev(), esp.ino()),
        "Expected systemd to write the boot policy to the primary ESP"
    );
    Ok(())
}

// Other installations may have their own pcrlock credentials on the same ESP.
fn current_credential(dir: &Path, policy: &[u8]) -> Result<(OsString, Vec<u8>)> {
    let mut found = None;
    for entry in fs::read_dir(dir).with_context(|| format!("Failed to read {dir:?}"))? {
        let entry = entry?;
        let filename = entry.file_name();
        let Some(name) = filename.to_str().and_then(|s| s.strip_suffix(".cred")) else {
            continue;
        };
        if !name.starts_with("pcrlock.") || !entry.file_type()?.is_file() {
            continue;
        }
        let mut file = File::open(entry.path())?;
        let output = Command::new("systemd-creds")
            .args(["decrypt", "--allow-null", "--newline=yes"])
            .arg(format!("--name={}", name.to_ascii_lowercase()))
            .args(["-", "-"])
            .stdin(file.try_clone()?)
            .output()
            .context("Failed to run systemd-creds")?;
        if output.status.success() && output.stdout == policy {
            ensure!(
                found.is_none(),
                "Multiple boot credentials match the current pcrlock policy"
            );
            // Copy from the same file that systemd-creds checked.
            file.rewind()?;
            let mut contents = Vec::new();
            file.read_to_end(&mut contents)?;
            found = Some((filename, contents));
        }
    }
    found.context("No boot credential matches the current pcrlock policy")
}

fn write_credential(dest: &Path, contents: &[u8]) -> Result<()> {
    if fs::read(dest).is_ok_and(|existing| existing == contents) {
        return Ok(());
    }

    let dir = dest.parent().context("Missing credential directory")?;
    fs::create_dir_all(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    tmp.write_all(contents)?;
    tmp.as_file().sync_all()?;
    ensure!(
        fs::read(tmp.path())? == contents,
        "Boot credential verification failed"
    );
    tmp.persist(dest)?;
    syncfs(File::open(dir)?)?;
    Ok(())
}

// make-policy can succeed without writing a credential on an unchanged policy.
pub fn mirror_policy(primary: &Path, extra: &[PathBuf], policy: &Path) -> Result<()> {
    let policy = fs::read(policy).with_context(|| format!("Failed to read {policy:?}"))?;
    let (filename, contents) = current_credential(&primary.join("loader/credentials"), &policy)?;
    for esp in extra {
        let dest = esp.join("loader/credentials").join(&filename);
        write_credential(&dest, &contents)
            .with_context(|| format!("Failed to copy the pcrlock credential to {dest:?}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_replace_stale_credentials() -> Result<()> {
        let esp = tempfile::tempdir()?;
        let dest = esp.path().join("loader/credentials/pcrlock.test.cred");
        write_credential(&dest, b"old")?;
        let first = File::open(&dest)?;
        write_credential(&dest, b"old")?;
        assert_eq!(first.metadata()?.ino(), fs::metadata(&dest)?.ino());
        write_credential(&dest, b"new")?;
        assert_eq!(fs::read(&dest)?, b"new");
        Ok(())
    }

    #[test]
    fn failed_replacement_leaves_no_temporary_file() -> Result<()> {
        let esp = tempfile::tempdir()?;
        let dest = esp.path().join("pcrlock.test.cred");
        fs::create_dir(&dest)?;
        assert!(write_credential(&dest, b"new").is_err());
        assert!(dest.is_dir());
        assert_eq!(fs::read_dir(esp.path())?.count(), 1);
        Ok(())
    }
}
