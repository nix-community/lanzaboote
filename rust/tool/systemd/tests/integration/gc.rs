use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use tempfile::tempdir;

use crate::common::{self, count_files};

#[test]
fn keep_only_configured_number_of_generations() -> Result<()> {
    let esp_mountpoint = tempdir()?;
    let tmpdir = tempdir()?;
    let profiles = tempdir()?;
    let generation_links: Vec<PathBuf> = [1, 2, 3]
        .into_iter()
        .map(|v| {
            common::setup_generation_link(tmpdir.path(), profiles.path(), v)
                .expect("Failed to setup generation link")
        })
        .collect();
    let stub_count = || count_files(&esp_mountpoint.path().join("EFI/Linux")).unwrap();
    let kernel_and_initrd_count = || count_files(&esp_mountpoint.path().join("EFI/nixos")).unwrap();

    // Install all 3 generations.
    let output0 = common::lanzaboote_install(0, esp_mountpoint.path(), generation_links.clone())?;
    assert!(output0.status.success());
    assert_eq!(stub_count(), 6, "Wrong number of stubs after installation");
    assert_eq!(
        kernel_and_initrd_count(),
        2,
        "Wrong number of kernels & initrds after installation"
    );

    // Call `lanzatool install` again with a config limit of 2 and assert that one is deleted.
    // In addition, the garbage kernel should be deleted as well.
    let output1 = common::lanzaboote_install(2, esp_mountpoint.path(), generation_links)?;
    assert!(output1.status.success());
    assert_eq!(stub_count(), 4, "Wrong number of stubs after gc.");
    assert_eq!(
        kernel_and_initrd_count(),
        2,
        "Wrong number of kernels & initrds after gc."
    );

    Ok(())
}

#[test]
fn revoke_excluded_measurements_even_when_gc_is_disabled() -> Result<()> {
    let esp = tempdir()?;
    let tmpdir = tempdir()?;
    let profiles = tempdir()?;
    let generations = [
        common::setup_generation_link(tmpdir.path(), profiles.path(), 1)?,
        common::setup_generation_link(tmpdir.path(), profiles.path(), 2)?,
    ];
    let pcrlock = tempdir()?;
    let variants = pcrlock.path().join("635-lanzaboote.pcrlock.d");
    let mut installer = common::Lanzaboote::new();
    installer.arg("--pcrlock-directory").arg(pcrlock.path());
    let initial = installer.install(esp.path(), &generations)?;
    assert!(initial.status.success());
    for version in [1, 2] {
        assert!(variants.join(format!("{version}-rescue.pcrlock")).is_file());
    }

    // Break the older generation so ordinary GC cannot hide missing revocation.
    fs::remove_file(generations[0].join("boot.json"))?;

    // Add a second specialisation now so a cached measurement cannot satisfy the check.
    let bootspec = generations[1].join("boot.json");
    let mut spec: serde_json::Value = serde_json::from_slice(&fs::read(&bootspec)?)?;
    let specialisations = &mut spec["org.nixos.specialisation.v1"];
    specialisations["other-rescue"] = specialisations["rescue"].clone();
    fs::write(bootspec, serde_json::to_vec(&spec)?)?;

    installer.arg("--pcrlock-exclude-specialisation=rescue");
    let update = installer.install(esp.path(), &generations)?;
    assert!(update.status.success());
    for version in [1, 2] {
        assert!(!variants.join(format!("{version}-rescue.pcrlock")).exists());
        assert!(variants.join(format!("{version}.pcrlock")).is_file());
    }
    assert!(variants.join("2-other-rescue.pcrlock").is_file());

    // A directory in place of a file makes removal fail even when run as root.
    fs::create_dir(variants.join("1-off-line.pcrlock"))?;
    installer.arg("--pcrlock-exclude-specialisation=off-line");
    let output = installer.install(esp.path(), &generations)?;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("1-off-line.pcrlock"));
    Ok(())
}

#[test]
fn delete_garbage_kernel() -> Result<()> {
    let esp_mountpoint = tempdir()?;
    let tmpdir = tempdir()?;
    let profiles = tempdir()?;
    let generation_links: Vec<PathBuf> = [1, 2, 3]
        .into_iter()
        .map(|v| {
            common::setup_generation_link(tmpdir.path(), profiles.path(), v)
                .expect("Failed to setup generation link")
        })
        .collect();
    let stub_count = || count_files(&esp_mountpoint.path().join("EFI/Linux")).unwrap();
    let kernel_and_initrd_count = || count_files(&esp_mountpoint.path().join("EFI/nixos")).unwrap();

    // Install all 3 generations.
    let output0 = common::lanzaboote_install(0, esp_mountpoint.path(), generation_links.clone())?;
    assert!(output0.status.success());

    // Create a garbage kernel, which should be deleted.
    fs::write(
        esp_mountpoint.path().join("EFI/nixos/kernel-garbage.efi"),
        "garbage",
    )?;

    // Call `lanzatool install` again with a config limit of 2.
    // In addition, the garbage kernel should be deleted as well.
    let output1 = common::lanzaboote_install(2, esp_mountpoint.path(), generation_links)?;
    assert!(output1.status.success());

    assert_eq!(stub_count(), 4, "Wrong number of stubs after gc.");
    assert_eq!(
        kernel_and_initrd_count(),
        2,
        "Wrong number of kernels & initrds after gc."
    );

    Ok(())
}

#[test]
fn keep_unrelated_files_on_esp() -> Result<()> {
    let esp_mountpoint = tempdir()?;
    let tmpdir = tempdir()?;
    let profiles = tempdir()?;
    let generation_links: Vec<PathBuf> = [1, 2, 3]
        .into_iter()
        .map(|v| {
            common::setup_generation_link(tmpdir.path(), profiles.path(), v)
                .expect("Failed to setup generation link")
        })
        .collect();

    // Install all 3 generations.
    let output0 = common::lanzaboote_install(0, esp_mountpoint.path(), generation_links.clone())?;
    assert!(output0.status.success());

    let unrelated_loader_config = esp_mountpoint.path().join("loader/loader.conf");
    let unrelated_uki = esp_mountpoint.path().join("EFI/Linux/ubuntu.efi");
    let unrelated_os = esp_mountpoint.path().join("EFI/windows");
    let unrelated_firmware = esp_mountpoint.path().join("dell");
    fs::File::create(&unrelated_loader_config)?;
    fs::File::create(&unrelated_uki)?;
    fs::create_dir(&unrelated_os)?;
    fs::create_dir(&unrelated_firmware)?;

    // Call `lanzatool install` again with a config limit of 2.
    let output1 = common::lanzaboote_install(2, esp_mountpoint.path(), generation_links)?;
    assert!(output1.status.success());

    assert!(unrelated_loader_config.exists());
    assert!(unrelated_uki.exists());
    assert!(unrelated_os.exists());
    assert!(unrelated_firmware.exists());

    Ok(())
}

fn find_file_with_prefix(path: impl AsRef<Path>, prefix: &str) {
    let found = fs::read_dir(path)
        .expect("Directory doesn't exist")
        .find(|entry| {
            entry.as_ref().is_ok_and(|e| {
                e.path()
                    .file_name()
                    .is_some_and(|filename| filename.to_string_lossy().starts_with(prefix))
            })
        });
    assert!(found.is_some_and(|e| e.is_ok()));
}

#[test]
fn keep_protected_boot() -> Result<()> {
    let esp_mountpoint = tempdir()?;
    let tmpdir = tempdir()?;
    let profiles = tempdir()?;
    let mut generation_links: Vec<PathBuf> = [1, 2, 3]
        .into_iter()
        .map(|v| {
            common::setup_generation_link(tmpdir.path(), profiles.path(), v)
                .expect("Failed to setup generation link")
        })
        .collect();
    let stub_count = || count_files(&esp_mountpoint.path().join("EFI/Linux")).unwrap();
    let kernel_and_initrd_count = || count_files(&esp_mountpoint.path().join("EFI/nixos")).unwrap();

    // Install all 3 generations.
    let output0 =
        common::Lanzaboote::new().install(esp_mountpoint.path(), generation_links.clone())?;
    assert!(output0.status.success());
    assert_eq!(stub_count(), 6, "Wrong number of stubs after installation");
    assert_eq!(
        kernel_and_initrd_count(),
        2,
        "Wrong number of kernels & initrds after installation"
    );

    let uki_dir = esp_mountpoint.path().join("EFI/Linux");
    find_file_with_prefix(&uki_dir, "nixos-generation-1");
    find_file_with_prefix(&uki_dir, "nixos-generation-2");
    find_file_with_prefix(&uki_dir, "nixos-generation-3");

    // Add a new generation
    generation_links.push(
        common::setup_generation_link(tmpdir.path(), profiles.path(), 4)
            .expect("Failed to setup generation link"),
    );

    // Call `lanzatool install` again with a config limit of 2 and assert that one is deleted.
    // In addition, the garbage kernel should be deleted as well.
    let output1 = common::Lanzaboote::new()
        .config_limit(3)
        .protected_system(generation_links[0].clone())
        .install(esp_mountpoint.path(), generation_links)?;
    assert!(output1.status.success());
    assert_eq!(stub_count(), 6, "Wrong number of stubs after gc.");
    assert_eq!(
        kernel_and_initrd_count(),
        2,
        "Wrong number of kernels & initrds after gc."
    );

    let uki_dir = esp_mountpoint.path().join("EFI/Linux");
    // Note how 1 is preserved because it's the booted version
    find_file_with_prefix(&uki_dir, "nixos-generation-1");
    // Note how 2 is missing here
    find_file_with_prefix(&uki_dir, "nixos-generation-3");
    find_file_with_prefix(&uki_dir, "nixos-generation-4");

    Ok(())
}
