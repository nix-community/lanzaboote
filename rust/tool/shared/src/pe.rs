use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use object::{
    read::pe::{ImageOptionalHeader, PeFile64},
    {LittleEndian as LE, U32, pe, pod},
};
use serde::{Deserialize, Serialize};

use crate::utils::file_hash;

#[derive(Debug, Serialize, Deserialize)]
pub struct StubParameters {
    pub lanzaboote_store_path: PathBuf,
    pub kernel_cmdline: Vec<String>,
    pub os_release_contents: Vec<u8>,
    pub kernel_store_path: PathBuf,
    pub initrd_store_path: PathBuf,
    /// Kernel path rooted at the ESP
    /// i.e. if you refer to /boot/efi/EFI/NixOS/kernel.efi
    /// this gets turned into \\EFI\\NixOS\\kernel.efi as a UTF-16 string
    /// at assembling time.
    pub kernel_path_at_esp: String,
    /// Same as kernel.
    pub initrd_path_at_esp: String,
}

impl StubParameters {
    pub fn new(
        lanzaboote_stub: &Path,
        kernel_path: &Path,
        initrd_path: &Path,
        kernel_target: &Path,
        initrd_target: &Path,
        esp: &Path,
    ) -> Result<Self> {
        // Resolve maximally those paths
        // We won't verify they are store paths, otherwise the mocking strategy will fail for our
        // unit tests.

        Ok(Self {
            lanzaboote_store_path: lanzaboote_stub.to_path_buf(),
            kernel_store_path: kernel_path.to_path_buf(),
            initrd_store_path: initrd_path.to_path_buf(),
            kernel_path_at_esp: esp_relative_uefi_path(esp, kernel_target)?,
            initrd_path_at_esp: esp_relative_uefi_path(esp, initrd_target)?,
            kernel_cmdline: Vec::new(),
            os_release_contents: Vec::new(),
        })
    }

    pub fn with_os_release_contents(mut self, os_release_contents: &[u8]) -> Self {
        self.os_release_contents = os_release_contents.to_vec();
        self
    }

    pub fn with_cmdline(mut self, cmdline: &[String]) -> Self {
        self.kernel_cmdline = cmdline.to_vec();
        self
    }
}

/// Performs the evil operation
/// of calling the appender script to append
/// initrd "secrets" (not really) to the initrd.
pub fn append_initrd_secrets(
    append_initrd_secrets_path: &Path,
    initrd_path: &PathBuf,
    generation_version: u64,
) -> Result<()> {
    let status = Command::new(append_initrd_secrets_path)
        .args(vec![initrd_path])
        .status()
        .context("Failed to append initrd secrets")?;
    if !status.success() {
        return Err(anyhow::anyhow!(
            "Failed to append initrd secrets for generation {} with args `{:?}`",
            generation_version,
            vec![append_initrd_secrets_path, initrd_path]
        ));
    }

    Ok(())
}

pub struct Image {
    data: Vec<u8>,
}

impl Image {
    fn new(data: Vec<u8>) -> Self {
        Self { data }
    }

    pub fn assemble(stub_parameters: &StubParameters) -> Result<Self> {
        let mut image = Self::new(
            fs::read(&stub_parameters.lanzaboote_store_path).with_context(|| {
                format!(
                    "Failed to read stub from Nix Store: {}",
                    stub_parameters.lanzaboote_store_path.display()
                )
            })?,
        );

        image.add_section(".osrel", &stub_parameters.os_release_contents)?;
        image.add_section(".cmdline", stub_parameters.kernel_cmdline.join(" "))?;
        image.add_section(".initrd", &stub_parameters.initrd_path_at_esp)?;
        image.add_section(".linux", &stub_parameters.kernel_path_at_esp)?;
        image.add_section(".initrdh", file_hash(&stub_parameters.initrd_store_path)?)?;
        image.add_section(".linuxh", file_hash(&stub_parameters.kernel_store_path)?)?;

        Ok(image)
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.data
    }

    fn add_section(&mut self, name: impl AsRef<str>, data: impl AsRef<[u8]>) -> Result<()> {
        let name = name.as_ref();
        let file = PeFile64::parse(&*self.data)?;
        let file_header = &file.nt_headers().file_header;
        let opt = &file.nt_headers().optional_header;
        let sect_align = opt.section_alignment();
        let file_align = usize::try_from(opt.file_alignment())?;
        let headers_end = usize::try_from(opt.size_of_headers())?;
        if headers_end > self.data.len() {
            bail!("SizeOfHeaders is past the end of the file")
        }

        // Find the free slot after the last section header.
        let nt = usize::try_from(file.dos_header().nt_headers_offset())?;
        let count = file_header.number_of_sections.get(LE);
        let slot = nt
            .strict_add(size_of::<u32>()) // PE signature
            .strict_add(size_of::<pe::ImageFileHeader>())
            .strict_add(usize::from(file_header.size_of_optional_header.get(LE)))
            .strict_add(usize::from(count) * size_of::<pe::ImageSectionHeader>());
        if name.len() > 8 {
            bail!("Section name '{name}' too long. Can only be 8 bytes")
        }
        if slot.strict_add(size_of::<pe::ImageSectionHeader>()) > headers_end {
            bail!("No more room for another PE section")
        }

        // Lay out the new section, in memory and in the file.
        let rva = opt.size_of_image().next_multiple_of(sect_align);
        let size = u32::try_from(data.as_ref().len())?;
        let image_size = (rva.checked_add(size).context("")?).next_multiple_of(sect_align);
        let offset = self.data.len().next_multiple_of(file_align);
        let raw_size = data.as_ref().len().next_multiple_of(file_align);

        // Like objcopy, recompute this from the raw sizes of all initialized data sections.
        let initialized_data = file
            .section_table()
            .iter()
            .filter(|s| {
                s.characteristics
                    .get(LE)
                    .contains(pe::IMAGE_SCN_CNT_INITIALIZED_DATA)
            })
            .map(|s| s.size_of_raw_data.get(LE))
            .sum::<u32>()
            .strict_add(u32::try_from(raw_size)?);

        // Append the data, padded to the file alignment.
        self.data.resize(offset, 0);
        self.data.extend_from_slice(data.as_ref());
        self.data.resize(offset.strict_add(raw_size), 0);

        // Fill in the section header.
        let (header, _) = pod::from_bytes_mut::<pe::ImageSectionHeader>(&mut self.data[slot..])
            .ok()
            .context("Invalid section header")?;
        *header = pe::ImageSectionHeader::default();
        header.name[..name.len()].copy_from_slice(name.as_bytes());
        header.virtual_size = U32::new(LE, size);
        header.virtual_address = U32::new(LE, rva);
        header.size_of_raw_data = U32::new(LE, raw_size.try_into()?);
        header.pointer_to_raw_data = U32::new(LE, offset.try_into()?);
        header.characteristics = U32::new(
            LE,
            pe::IMAGE_SCN_CNT_INITIALIZED_DATA | pe::IMAGE_SCN_MEM_READ,
        );

        // Update the image headers.
        let (nt, _) = pod::from_bytes_mut::<pe::ImageNtHeaders64>(&mut self.data[nt..])
            .ok()
            .context("Invalid NT headers")?;
        nt.file_header
            .number_of_sections
            .set(LE, count.strict_add(1));
        nt.optional_header
            .size_of_initialized_data
            .set(LE, initialized_data);
        nt.optional_header.size_of_image.set(LE, image_size);
        nt.optional_header.check_sum.set(LE, 0);

        Ok(())
    }
}

/// Convert a path to an UEFI path relative to the specified ESP.
fn esp_relative_uefi_path(esp: &Path, path: &Path) -> Result<String> {
    let relative_path = path
        .strip_prefix(esp)
        .with_context(|| format!("Failed to strip esp prefix: {:?} from: {:?}", esp, path))?;
    let uefi_path = uefi_path(relative_path)?;
    Ok(format!("\\{}", uefi_path))
}

/// Convert a path to a UEFI string representation.
///
/// This might not _necessarily_ produce a valid UEFI path, since some UEFI implementations might
/// not support UTF-8 strings. A Rust String, however, is _always_ valid UTF-8.
fn uefi_path(path: &Path) -> Result<String> {
    path.to_str()
        .to_owned()
        .map(|x| x.replace('/', "\\"))
        .with_context(|| format!("Failed to convert {:?} to an UEFI path", path))
}

/// Read the data from a section of a PE binary.
///
/// The binary is supplied as a `u8` slice.
pub fn read_section_data<'a>(file_data: &'a [u8], section_name: &str) -> Option<&'a [u8]> {
    let pe_binary = goblin::pe::PE::parse(file_data).ok()?;

    pe_binary
        .sections
        .iter()
        .find(|s| s.name().unwrap() == section_name)
        .and_then(|s| {
            let section_start: usize = s.pointer_to_raw_data.try_into().ok()?;
            assert!(s.virtual_size <= s.size_of_raw_data);
            let section_end: usize = section_start + usize::try_from(s.virtual_size).ok()?;
            Some(&file_data[section_start..section_end])
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convert_to_valid_uefi_path_relative_to_esp() {
        let esp = Path::new("esp");
        let path = Path::new("esp/lanzaboote/is/great.txt");
        let converted_path = esp_relative_uefi_path(esp, path).unwrap();
        let expected_path = String::from("\\lanzaboote\\is\\great.txt");
        assert_eq!(converted_path, expected_path);
    }

    #[test]
    fn convert_to_valid_uefi_path() {
        let path = Path::new("lanzaboote/is/great.txt");
        let converted_path = uefi_path(path).unwrap();
        let expected_path = String::from("lanzaboote\\is\\great.txt");
        assert_eq!(converted_path, expected_path);
    }

    fn systemd_stub() -> Result<Vec<u8>> {
        #[cfg(target_arch = "aarch64")]
        static SYSTEMD_STUB_FILENAME: &str = "linuxaa64.efi.stub";
        #[cfg(target_arch = "x86_64")]
        static SYSTEMD_STUB_FILENAME: &str = "linuxx64.efi.stub";

        let test_systemd = std::env::var("TEST_SYSTEMD")?;
        let path = format!("{test_systemd}/lib/systemd/boot/efi/{SYSTEMD_STUB_FILENAME}",);

        fs::read(path).context("Failed to read systemd stub")
    }

    #[test]
    fn write_read_data_from_pe() -> Result<()> {
        let mut image = Image::new(systemd_stub()?);
        image.add_section(".suppe", "SUPPE")?;
        assert_eq!(
            read_section_data(image.as_slice(), ".suppe"),
            Some(b"SUPPE".as_slice())
        );
        Ok(())
    }

    #[test]
    fn too_long_section_name() -> Result<()> {
        let mut image = Image::new(systemd_stub()?);
        let result = image.add_section(".longsuppe", "SUPPE");
        assert!(result.is_err());
        Ok(())
    }

    #[test]
    fn section_name_8_bytes() -> Result<()> {
        let mut image = Image::new(systemd_stub()?);
        let result = image.add_section("12345678", "SUPPE");
        assert!(result.is_ok());
        Ok(())
    }

    #[test]
    /// Eventually fail to add new PE sections.
    ///
    /// Don't hardcode a specific value because this might change between systemd versions.
    fn too_many_sections() -> Result<()> {
        let mut image = Image::new(systemd_stub()?);
        let mut result: Result<()> = Ok(());

        while result.is_ok() {
            result = image.add_section(".section", "SUPPE");
        }
        // Icky to test error strings but otherwise we cannot really by sure why the function
        // failed.
        assert_eq!(
            "No more room for another PE section",
            result.err().unwrap().to_string()
        );
        Ok(())
    }
}
