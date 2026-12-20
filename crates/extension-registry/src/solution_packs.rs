//! The solution packs a registry lists.
//!
//! They live in the same `registry.json` as extensions, under
//! `solution_packs`, and are read separately: an invalid pack entry hides the
//! packs, never the extensions. A pack's archive is a release asset whose URL
//! follows from the listed repository, tag and file name, so installing one
//! needs no call to GitHub's rate-limited API.

use std::collections::HashSet;

use attricat_extension_manifest::extensions::SUPPORTED_HOST_API;
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

use crate::{
    EXTENSION_ARCHIVE_SUFFIX, ExtensionIcon, GitHubRegistry, GitHubRepository, IconMediaType,
    MAX_REGISTRY_DESCRIPTION_BYTES, MAX_REGISTRY_ENTRIES, MAX_REGISTRY_HOST_API_BYTES,
    MAX_REGISTRY_ICON_BYTES, MAX_REGISTRY_ID_BYTES, MAX_REGISTRY_NAME_BYTES,
    MAX_REGISTRY_VERSION_BYTES, MAX_REGISTRY_VERSIONS, REGISTRY_INDEX_VERSION, RegistryError,
    valid_icon_path, valid_sha256_hex,
};

/// Longest release tag or asset file name an entry may name.
const MAX_RELEASE_NAME_BYTES: usize = 128;
/// Longest default prefix; the pack planner's own limit.
const MAX_DEFAULT_PREFIX_BYTES: usize = 32;
const MAX_PREREQUISITES: usize = 16;

/// The Attricat version this server is, which an entry's `attricat` range is
/// compared with.
pub const ATTRICAT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Deserialize)]
struct SolutionPackIndex {
    registry_version: u32,
    /// Registries written before packs were listed have none.
    #[serde(default)]
    solution_packs: Vec<SolutionPackEntry>,
}

#[derive(Deserialize)]
struct SolutionPackEntry {
    id: String,
    name: String,
    description: String,
    /// A path inside the pack's repository to its SVG or PNG icon.
    #[serde(default)]
    icon: Option<String>,
    repository: String,
    default_prefix: String,
    #[serde(default)]
    sample_data: bool,
    versions: Vec<ReviewedSolutionPackVersion>,
}

/// One reviewed pack release: where its archive is, the digest it must have
/// and what it needs.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ReviewedSolutionPackVersion {
    pub version: String,
    /// The release tag, such as `plm-v0.1.0`: one repository holds many packs.
    pub tag: String,
    /// The archive's file name in that release.
    pub asset: String,
    pub sha256: String,
    pub host_api: String,
    /// The Attricat versions whose features the pack uses.
    pub attricat: String,
    #[serde(default)]
    pub prerequisites: Vec<RegistryPrerequisite>,
}

/// Another listed pack that must be installed first.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RegistryPrerequisite {
    pub id: String,
    pub version: String,
}

/// A pack the official registry offers.
#[derive(Clone, Debug, Serialize)]
pub struct DiscoveredSolutionPack {
    pub id: String,
    pub name: String,
    pub description: String,
    /// The path inside the pack's repository its icon is at, as listed. Use
    /// [`Self::icon_path`] to read it.
    pub icon: Option<String>,
    /// Canonical GitHub identity of the repository that releases the pack.
    pub repository: String,
    pub default_prefix: String,
    pub sample_data: bool,
    pub versions: Vec<ReviewedSolutionPackVersion>,
}

impl DiscoveredSolutionPack {
    /// The pack's icon path and format, when it names one this host serves:
    /// an SVG or PNG at a plain path inside its repository.
    pub fn icon_path(&self) -> Option<(&str, IconMediaType)> {
        let path = self.icon.as_deref().filter(|path| valid_icon_path(path))?;
        Some((path, IconMediaType::of_path(path)?))
    }

    /// The highest version this server can run that `range` accepts.
    pub fn latest_compatible(
        &self,
        range: Option<&VersionReq>,
    ) -> Option<&ReviewedSolutionPackVersion> {
        self.versions
            .iter()
            .filter(|listed| listed.runs_here())
            .filter_map(|listed| Some((Version::parse(&listed.version).ok()?, listed)))
            .filter(|(version, _)| range.is_none_or(|range| range.matches(version)))
            .max_by(|left, right| left.0.cmp(&right.0))
            .map(|(_, listed)| listed)
    }
}

impl ReviewedSolutionPackVersion {
    fn runs_here(&self) -> bool {
        accepts(&self.host_api, SUPPORTED_HOST_API) && accepts(&self.attricat, ATTRICAT_VERSION)
    }

    fn is_valid(&self) -> bool {
        self.version.len() <= MAX_REGISTRY_VERSION_BYTES
            && Version::parse(&self.version).is_ok()
            && valid_release_name(&self.tag)
            && valid_release_name(&self.asset)
            && self.asset.ends_with(EXTENSION_ARCHIVE_SUFFIX)
            && valid_sha256_hex(&self.sha256)
            && valid_range(&self.host_api)
            && valid_range(&self.attricat)
            && self.prerequisites.len() <= MAX_PREREQUISITES
            && self.prerequisites.iter().all(|prerequisite| {
                valid_pack_id(&prerequisite.id) && valid_range(&prerequisite.version)
            })
    }
}

fn accepts(range: &str, version: &str) -> bool {
    VersionReq::parse(range)
        .ok()
        .zip(Version::parse(version).ok())
        .is_some_and(|(range, version)| range.matches(&version))
}

fn valid_range(range: &str) -> bool {
    range.len() <= MAX_REGISTRY_HOST_API_BYTES && VersionReq::parse(range).is_ok()
}

fn valid_pack_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_REGISTRY_ID_BYTES
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

/// Tags and file names become URL path segments, so they are spelled with
/// characters that need no escaping and cannot leave the release.
fn valid_release_name(name: &str) -> bool {
    valid_pack_id(name) && name.len() <= MAX_RELEASE_NAME_BYTES && !name.starts_with('.')
}

fn valid_default_prefix(prefix: &str) -> bool {
    prefix.len() <= MAX_DEFAULT_PREFIX_BYTES
        && prefix.starts_with(|first: char| first.is_ascii_lowercase())
        && !prefix.ends_with('_')
        && prefix
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// Parses the packs of a `registry.json` document. Any invalid entry rejects
/// the whole list, so a registry never lists less than it means to review.
pub fn parse_solution_packs(bytes: &[u8]) -> Result<Vec<DiscoveredSolutionPack>, RegistryError> {
    let index: SolutionPackIndex =
        serde_json::from_slice(bytes).map_err(|_| RegistryError::InvalidResponse)?;
    if index.registry_version != REGISTRY_INDEX_VERSION
        || index.solution_packs.len() > MAX_REGISTRY_ENTRIES
    {
        return Err(RegistryError::InvalidResponse);
    }
    let mut ids = HashSet::new();
    index
        .solution_packs
        .into_iter()
        .map(|entry| {
            let mut versions = HashSet::new();
            let valid = valid_pack_id(&entry.id)
                && !entry.name.trim().is_empty()
                && entry.name.len() <= MAX_REGISTRY_NAME_BYTES
                && !entry.description.trim().is_empty()
                && entry.description.len() <= MAX_REGISTRY_DESCRIPTION_BYTES
                && entry
                    .icon
                    .as_ref()
                    .is_none_or(|icon| icon.len() <= MAX_REGISTRY_ICON_BYTES)
                && valid_default_prefix(&entry.default_prefix)
                && !entry.versions.is_empty()
                && entry.versions.len() <= MAX_REGISTRY_VERSIONS
                && entry.versions.iter().all(|listed| {
                    listed.is_valid() && versions.insert(Version::parse(&listed.version).ok())
                })
                && ids.insert(entry.id.clone());
            if !valid {
                return Err(RegistryError::InvalidResponse);
            }
            Ok(DiscoveredSolutionPack {
                repository: entry.repository.parse::<GitHubRepository>()?.identity(),
                id: entry.id,
                name: entry.name,
                description: entry.description,
                icon: entry.icon,
                default_prefix: entry.default_prefix,
                sample_data: entry.sample_data,
                versions: entry.versions,
            })
        })
        .collect()
}

impl GitHubRegistry {
    /// The solution packs `source` lists.
    pub async fn discover_solution_packs(
        &self,
        source: &GitHubRepository,
    ) -> Result<Vec<DiscoveredSolutionPack>, RegistryError> {
        parse_solution_packs(&self.registry_index(source).await?)
    }

    /// Downloads a listed pack release and checks it against its reviewed
    /// digest. The URL is built from the registry entry, never taken from a
    /// caller.
    pub async fn download_solution_pack(
        &self,
        pack: &DiscoveredSolutionPack,
        release: &ReviewedSolutionPackVersion,
    ) -> Result<Vec<u8>, RegistryError> {
        let repository = pack.repository.parse::<GitHubRepository>()?;
        let url = format!(
            "{}{}/{}",
            repository.release_asset_origin(),
            release.tag,
            release.asset
        )
        .parse()
        .map_err(|_| RegistryError::InvalidResponse)?;
        self.download_checked(url, Some(&release.sha256)).await
    }

    /// The icon a listed pack names, read from the default branch of its
    /// repository. A pack without one, or whose `icon` this host does not
    /// serve, has none.
    pub async fn solution_pack_icon(
        &self,
        pack: &DiscoveredSolutionPack,
    ) -> Result<ExtensionIcon, RegistryError> {
        let (path, media_type) = pack.icon_path().ok_or(RegistryError::NotFound)?;
        self.repository_icon(&pack.repository.parse()?, path, media_type)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(version: &str, attricat: &str) -> serde_json::Value {
        serde_json::json!({
            "version": version, "tag": format!("plm-v{version}"), "asset": "plm.tar.zst",
            "sha256": "a".repeat(64), "host_api": ">=1.0.0, <2.0.0", "attricat": attricat,
        })
    }

    fn index(edit: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
        let mut entry = serde_json::json!({
            "id": "attricat.plm", "name": "PLM", "description": "Products",
            "repository": "attricat/solution-packs", "default_prefix": "plm",
            "versions": [version("0.1.0", "*"), version("0.2.0", "*"), version("0.3.0", ">=999.0.0")],
        });
        edit(&mut entry);
        serde_json::to_vec(
            &serde_json::json!({"registry_version": 2, "extensions": [], "solution_packs": [entry]}),
        )
        .unwrap()
    }

    #[test]
    fn a_registry_without_packs_lists_none() {
        let packs = parse_solution_packs(br#"{"registry_version":2,"extensions":[]}"#).unwrap();
        assert!(packs.is_empty());
    }

    #[test]
    fn the_latest_version_this_server_runs_is_offered() {
        let pack = parse_solution_packs(&index(|_| {})).unwrap().remove(0);
        assert_eq!(pack.repository, "github:attricat/solution-packs");
        assert_eq!(pack.latest_compatible(None).unwrap().version, "0.2.0");
        let range = VersionReq::parse("<0.2.0").unwrap();
        assert_eq!(
            pack.latest_compatible(Some(&range)).unwrap().version,
            "0.1.0"
        );
        let newer = VersionReq::parse(">=0.3.0").unwrap();
        assert!(pack.latest_compatible(Some(&newer)).is_none());
    }

    #[test]
    fn a_pack_icon_is_served_only_from_a_plain_path() {
        let pack = parse_solution_packs(&index(|_| {})).unwrap().remove(0);
        assert!(pack.icon_path().is_none());
        let pack =
            parse_solution_packs(&index(|entry| entry["icon"] = "packs/plm/icon.svg".into()))
                .unwrap()
                .remove(0);
        assert_eq!(
            pack.icon_path(),
            Some(("packs/plm/icon.svg", IconMediaType::Svg))
        );
        for unsafe_path in ["../icon.svg", "packs/plm/icon.html"] {
            let pack = parse_solution_packs(&index(|entry| entry["icon"] = unsafe_path.into()))
                .unwrap()
                .remove(0);
            assert!(pack.icon_path().is_none(), "{unsafe_path}");
        }
        let long = "a".repeat(MAX_REGISTRY_ICON_BYTES + 1);
        assert!(parse_solution_packs(&index(|entry| entry["icon"] = long.into())).is_err());
    }

    #[test]
    fn entries_that_could_leave_their_release_are_rejected() {
        type Edit = fn(&mut serde_json::Value);
        let edits: [Edit; 7] = [
            |entry| entry["versions"][0]["tag"] = "../../other".into(),
            |entry| entry["versions"][0]["asset"] = "a/b.tar.zst".into(),
            |entry| entry["versions"][0]["asset"] = "plm.zip".into(),
            |entry| entry["versions"][0]["sha256"] = "abc".into(),
            |entry| entry["versions"][0]["attricat"] = "newest".into(),
            |entry| entry["default_prefix"] = "Plm_".into(),
            |entry| entry["repository"] = "https://example.com/a/b".into(),
        ];
        for edit in edits {
            assert!(parse_solution_packs(&index(edit)).is_err());
        }
    }
}
