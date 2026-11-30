use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use bootspec::BootJson;
use bootspec::BootSpec;
use bootspec::SpecialisationName;
use serde::{Deserialize, Serialize};
use time::Date;

/// (Possibly) extended Bootspec.
///
/// This struct currently does not have any extensions. We keep it around so that extension becomes
/// easy if/when we have to do it.
#[derive(Debug, Clone)]
pub struct ExtendedBootJson {
    pub bootspec: BootSpec,
    pub lanzaboote_extension: LanzabooteExtension,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LanzabooteExtension {
    pub sort_key: String,
}

impl Default for LanzabooteExtension {
    fn default() -> Self {
        Self {
            sort_key: String::from("lanzaboote"),
        }
    }
}

impl From<bootspec::Specialisation> for LanzabooteExtension {
    fn from(spec: bootspec::Specialisation) -> Self {
        spec.extensions
            .get("org.nix-community.lanzaboote")
            .and_then(|v| serde_json::from_value::<LanzabooteExtension>(v.clone()).ok())
            .unwrap_or_default()
    }
}

impl From<bootspec::BootJson> for LanzabooteExtension {
    fn from(spec: bootspec::BootJson) -> Self {
        spec.extensions
            .get("org.nix-community.lanzaboote")
            .and_then(|v| serde_json::from_value::<LanzabooteExtension>(v.clone()).ok())
            .unwrap_or_default()
    }
}

/// A system configuration.
///
/// Can be built from a GenerationLink.
///
/// NixOS represents a generation as a symlink to a toplevel derivation. This toplevel derivation
/// contains most of the information necessary to install the generation onto the EFI System
/// Partition. The only information missing is the version number which is encoded in the file name
/// of the generation link.
#[derive(Debug, Clone)]
pub struct Generation {
    /// Profile symlink index
    pub version: u64,
    /// Build time
    pub build_time: Option<Date>,
    /// Top-level specialisation name
    pub specialisation_name: Option<SpecialisationName>,
    /// Top-level extended boot specification
    pub spec: ExtendedBootJson,
    /// The set of specialisations of this generation
    pub specialisations: HashMap<SpecialisationName, Generation>,
    /// Label of the generation
    pub label: String,
}

/// A single entry of a generations list file.
/// The generations list file is a JSONL file where each line describes a single generation.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GenlistEntry {
    /// The generation index
    pub version: u64,
    /// The generation build time as a Unix timestamp
    pub build_time: Option<u64>,
    /// The generation Nix outpath
    pub outpath: PathBuf,
    /// An arbitrary label added to the boot entry
    #[serde(default)]
    pub label: String,
}

impl Generation {
    pub fn from_link(link: &GenerationLink) -> Result<Self> {
        let bootspec_path = link.path.join("boot.json");
        let boot_json: BootJson = Self::read_boot_json(&bootspec_path, &link.path)?;

        Self::parse_boot_json(link.version, link.build_time, None, boot_json)
    }

    pub fn from_genlist_entry(entry: GenlistEntry) -> Result<Self> {
        let bootspec_path = entry.outpath.join("boot.json");
        let boot_json: BootJson = Self::read_boot_json(&bootspec_path, &entry.outpath)?;

        let build_time = entry.build_time
            .map(|ts| {
                let ts = i64::try_from(ts).context("Generation build time is too large")?;
                time::OffsetDateTime::from_unix_timestamp(ts)
                    .context("Failed to parse the generation build time")
                    .map(|odt| odt.date())
            })
            .transpose()?;

        let mut generation = Self::parse_boot_json(entry.version, build_time, None, boot_json)?;
        generation.label = entry.label;
        Ok(generation)
    }

    /// Read the bootspec of a generation, synthesizing a replacement if it is missing.
    fn read_boot_json(bootspec_path: &Path, outpath: &Path) -> Result<BootJson> {
        fs::read(bootspec_path)
            .context("Failed to read bootspec file")
            .and_then(|raw| serde_json::from_slice(&raw).context("Failed to read bootspec JSON"))
            .or_else(|_err| {
                BootJson::synthesize_latest(outpath).context(
                    "Failed to read a bootspec (missing bootspec?) and failed to synthesize a valid replacement bootspec.",
                )
            })
    }

    fn parse_specialisation(
        version: u64,
        build_time: Option<Date>,
        specialisation_name: SpecialisationName,
        specialisation: bootspec::Specialisation,
    ) -> Result<Self> {
        Ok(Self {
            version,
            build_time,
            specialisation_name: Some(specialisation_name),
            spec: ExtendedBootJson {
                bootspec: specialisation.clone().generation,
                lanzaboote_extension: specialisation.clone().into(),
            },
            specialisations: Self::parse_specialisations(
                version,
                build_time,
                specialisation.generation.specialisations,
            )?,
            label: String::new(),
        })
    }

    fn parse_specialisations(
        version: u64,
        build_time: Option<Date>,
        specialisations: bootspec::Specialisations,
    ) -> Result<HashMap<SpecialisationName, Generation>> {
        specialisations
            .into_iter()
            .map(|(name, json)| {
                Self::parse_specialisation(version, build_time, name.clone(), json)
                    .map(|generation| (name, generation))
            })
            .collect::<Result<HashMap<SpecialisationName, Generation>>>()
    }

    fn parse_boot_json(
        version: u64,
        build_time: Option<Date>,
        specialisation_name: Option<SpecialisationName>,
        boot_json: BootJson,
    ) -> Result<Self> {
        let bootspec: BootSpec = boot_json.clone().generation.try_into()?;

        Ok(Self {
            version,
            build_time,
            specialisation_name,
            spec: ExtendedBootJson {
                bootspec: bootspec.clone(),
                lanzaboote_extension: boot_json.into(),
            },
            specialisations: Self::parse_specialisations(
                version,
                build_time,
                bootspec.specialisations,
            )?,
            label: String::new(),
        })
    }

    /// A helper for describe functions below.
    fn describe_specialisation(&self) -> String {
        if let Some(specialization) = &self.specialisation_name {
            format!("-{specialization}")
        } else {
            "".to_string()
        }
    }

    /// Describe the generation in a single line for humans.
    ///
    /// Emulates how NixOS's current systemd-boot-builder.py describes generations so that the user
    /// interface remains similar.
    ///
    /// This is currently implemented by poking around the filesystem to find the necessary data.
    /// Ideally, the needed data should be included in the bootspec.
    pub fn describe(&self) -> String {
        let build_time = self
            .build_time
            .map(|x| x.to_string())
            .unwrap_or_else(|| String::from("Unknown"));

        let label = if self.label.is_empty() {
            String::new()
        } else {
            format!(", {}", self.label)
        };

        format!(
            "Generation {}{}, {}{}",
            self.version,
            self.describe_specialisation(),
            build_time,
            label
        )
    }

    /// A unique short identifier.
    pub fn version_tag(&self) -> String {
        format!("{}{}", self.version, self.describe_specialisation(),)
    }
}

impl fmt::Display for Generation {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.version)
    }
}

fn read_build_time(path: &Path) -> Result<Date> {
    let build_time =
        time::OffsetDateTime::from_unix_timestamp(fs::symlink_metadata(path)?.mtime())?.date();
    Ok(build_time)
}

/// A link pointing to a generation.
///
/// Can be built from a symlink in /nix/var/nix/profiles/ alone because the name of the
/// symlink encodes the version number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationLink {
    pub version: u64,
    pub path: PathBuf,
    pub build_time: Option<Date>,
}

impl GenerationLink {
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self> {
        Ok(Self {
            version: parse_version(&path).context("Failed to parse version")?,
            path: PathBuf::from(path.as_ref()),
            build_time: read_build_time(path.as_ref()).ok(),
        })
    }
}

impl PartialOrd for GenerationLink {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for GenerationLink {
    fn cmp(&self, other: &Self) -> Ordering {
        self.version.cmp(&other.version)
    }
}

/// Parse version number from a path.
///
/// Expects a path in the format of "system-{version}-link".
fn parse_version(path: impl AsRef<Path>) -> Result<u64> {
    let generation_version = path
        .as_ref()
        .file_name()
        .and_then(|x| x.to_str())
        .and_then(|x| x.split('-').nth(1))
        .and_then(|x| x.parse::<u64>().ok())
        .with_context(|| format!("Failed to extract version from: {:?}", path.as_ref()))?;

    Ok(generation_version)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::BTreeSet;

    #[test]
    fn parse_version_correctly() {
        let path = Path::new("system-2-link");
        let parsed_version = parse_version(path).unwrap();
        assert_eq!(parsed_version, 2,);
    }

    #[test]
    fn generation_link_ordering() {
        let gen_0 = GenerationLink {
            version: 0,
            path: PathBuf::new(),
            build_time: None,
        };
        let gen_1 = GenerationLink {
            version: 1,
            path: PathBuf::new(),
            build_time: None,
        };
        assert!(gen_1 > gen_0)
    }

    #[test]
    fn generation_link_set() {
        let gen_0 = GenerationLink {
            version: 0,
            path: PathBuf::new(),
            build_time: None,
        };
        let gen_1 = GenerationLink {
            version: 1,
            path: PathBuf::new(),
            build_time: None,
        };

        let mut set = BTreeSet::new();
        set.insert(gen_0);
        set.insert(gen_1);

        let mut iter = set.iter();
        assert_eq!(iter.next().unwrap().version, 0);
        assert_eq!(iter.next().unwrap().version, 1);

        let mut reverse = set.iter().rev();
        assert_eq!(reverse.next().unwrap().version, 1);
        assert_eq!(reverse.next().unwrap().version, 0);
    }
}
