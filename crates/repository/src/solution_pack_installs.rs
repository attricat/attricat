//! Installing solution packs the official registry lists.
//!
//! An install is reviewed, then run. Reviewing resolves the pack with the
//! prerequisites the workspace still needs and plans the first of them.
//! Running, in a background task, applies each pack in turn and plans the next
//! one once its prerequisites are there. Every archive must have the digest
//! its registry entry pins.

use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use async_trait::async_trait;
use chrono::Utc;
use semver::{Version, VersionReq};
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    extension_registry::{
        DiscoveredSolutionPack, ExtensionIcon, GitHubRegistry, GitHubRepository, RegistryError,
        ReviewedSolutionPackVersion, parse_solution_packs,
    },
    repository::{
        AttricatRepository, CreateSolutionPackPlanRequest, NewSolutionPackInstallPack,
        RepositoryError, SolutionPackInstall, SolutionPackInstallPack, SolutionPackPlan,
        SolutionPackPlanSource,
    },
    solution_pack_extensions::{
        OfficialExtensionReleases, SolutionPackExtensionError, install_planned_extensions,
        resolve_official_extensions,
    },
    solution_packs::{BlueprintPublication, ValidatedSolutionPack},
    storage::ObjectStore,
};
use attricat_domain::states::SolutionPackInstallPackState;

/// The registry index a local directory of packs holds.
const LOCAL_INDEX_FILE: &str = "registry.json";

/// Packs the official registry lists, and their archives.
#[async_trait]
pub trait SolutionPackReleases: Send + Sync {
    async fn packs(&self) -> Result<Vec<DiscoveredSolutionPack>, RegistryError>;
    async fn download(
        &self,
        pack: &DiscoveredSolutionPack,
        release: &ReviewedSolutionPackVersion,
    ) -> Result<Vec<u8>, RegistryError>;
    /// The icon the pack names; `NotFound` when it names none this host
    /// serves.
    async fn icon(&self, pack: &DiscoveredSolutionPack) -> Result<ExtensionIcon, RegistryError>;
}

pub struct OfficialSolutionPacks {
    registry: Arc<GitHubRegistry>,
    source: GitHubRepository,
}

impl OfficialSolutionPacks {
    pub fn new(registry: Arc<GitHubRegistry>, source: GitHubRepository) -> Self {
        Self { registry, source }
    }
}

#[async_trait]
impl SolutionPackReleases for OfficialSolutionPacks {
    async fn packs(&self) -> Result<Vec<DiscoveredSolutionPack>, RegistryError> {
        self.registry.discover_solution_packs(&self.source).await
    }

    async fn download(
        &self,
        pack: &DiscoveredSolutionPack,
        release: &ReviewedSolutionPackVersion,
    ) -> Result<Vec<u8>, RegistryError> {
        self.registry.download_solution_pack(pack, release).await
    }

    async fn icon(&self, pack: &DiscoveredSolutionPack) -> Result<ExtensionIcon, RegistryError> {
        self.registry.solution_pack_icon(pack).await
    }
}

/// Development stand-in for the official registry: a directory with a
/// `registry.json` and the archives its packs name. Never use it in
/// production.
pub struct LocalSolutionPacks {
    root: PathBuf,
}

impl LocalSolutionPacks {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

#[async_trait]
impl SolutionPackReleases for LocalSolutionPacks {
    async fn packs(&self) -> Result<Vec<DiscoveredSolutionPack>, RegistryError> {
        let index = tokio::fs::read(self.root.join(LOCAL_INDEX_FILE))
            .await
            .map_err(|_| RegistryError::Unavailable)?;
        parse_solution_packs(&index)
    }

    async fn download(
        &self,
        _: &DiscoveredSolutionPack,
        release: &ReviewedSolutionPackVersion,
    ) -> Result<Vec<u8>, RegistryError> {
        // Index validation leaves no path separators in the asset name.
        tokio::fs::read(self.root.join(&release.asset))
            .await
            .map_err(|_| RegistryError::Unavailable)
    }

    /// Read below the directory, where the packs' repository layout puts it.
    async fn icon(&self, pack: &DiscoveredSolutionPack) -> Result<ExtensionIcon, RegistryError> {
        let (path, media_type) = pack.icon_path().ok_or(RegistryError::NotFound)?;
        // The path is relative with no `..`, so it stays inside the root.
        let bytes = tokio::fs::read(self.root.join(path))
            .await
            .map_err(|_| RegistryError::NotFound)?;
        Ok(ExtensionIcon {
            media_type,
            bytes: bytes.into(),
        })
    }
}

/// The icon of the listed pack `pack_id`.
pub async fn solution_pack_icon(
    sources: &SolutionPackSources,
    pack_id: &str,
) -> Result<Option<ExtensionIcon>, RepositoryError> {
    let packs = listed_packs(sources).await?;
    let Some(pack) = packs.iter().find(|pack| pack.id == pack_id) else {
        return Ok(None);
    };
    match sources.packs.icon(pack).await {
        Ok(icon) => Ok(Some(icon)),
        Err(RegistryError::NotFound) => Ok(None),
        Err(error) => {
            tracing::warn!(%error, pack_id, "solution pack icon fetch failed");
            Err(RepositoryError::SolutionPackRegistryUnavailable)
        }
    }
}

/// Everything installing a pack reads or writes outside the database.
#[derive(Clone)]
pub struct SolutionPackSources {
    pub packs: Arc<dyn SolutionPackReleases>,
    pub extensions: Arc<dyn OfficialExtensionReleases>,
    pub object_store: Arc<dyn ObjectStore>,
}

/// A listed pack as one workspace sees it.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct SolutionPackCatalogEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Whether the pack names an icon, which `GET
    /// /solution-packs/catalog/{pack_id}/icon` serves.
    pub has_icon: bool,
    pub repository: String,
    pub default_prefix: String,
    pub sample_data: bool,
    /// The version an install would use; none when this server can run none.
    pub version: Option<String>,
    /// The other packs that version needs, directly.
    pub prerequisites: Vec<CatalogPrerequisite>,
    /// The newest application of this pack in the workspace.
    pub installed: Option<InstalledSolutionPack>,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct CatalogPrerequisite {
    pub id: String,
    pub name: String,
    pub installed: bool,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct InstalledSolutionPack {
    pub version: String,
    pub application_id: Uuid,
}

/// What to install, and how.
#[derive(Clone, Debug)]
pub struct ReviewSolutionPackInstall {
    pub pack_id: String,
    /// Prefixes by pack ID; a pack without one uses its registry default.
    pub prefixes: BTreeMap<String, String>,
    pub include_sample_data: bool,
}

fn registry_error(pack_id: &str, error: &RegistryError) -> RepositoryError {
    match error {
        RegistryError::DigestMismatch => RepositoryError::SolutionPackReleaseMismatch {
            pack_id: pack_id.to_owned(),
        },
        _ => RepositoryError::SolutionPackRegistryUnavailable,
    }
}

async fn listed_packs(
    sources: &SolutionPackSources,
) -> Result<Vec<DiscoveredSolutionPack>, RepositoryError> {
    sources.packs.packs().await.map_err(|error| {
        tracing::warn!(%error, "solution pack discovery failed");
        RepositoryError::SolutionPackRegistryUnavailable
    })
}

/// Completed applications by pack ID, newest first.
struct InstalledPacks(Vec<(String, String, Uuid)>);

impl InstalledPacks {
    async fn read(repository: &AttricatRepository) -> Result<Self, RepositoryError> {
        Ok(Self(repository.installed_solution_packs().await?))
    }

    fn newest(&self, pack_id: &str) -> Option<InstalledSolutionPack> {
        self.0
            .iter()
            .find(|(id, ..)| id == pack_id)
            .map(|(_, version, application_id)| InstalledSolutionPack {
                version: version.clone(),
                application_id: *application_id,
            })
    }

    fn satisfies(&self, pack_id: &str, range: &VersionReq) -> bool {
        self.0.iter().any(|(id, version, _)| {
            id == pack_id && Version::parse(version).is_ok_and(|version| range.matches(&version))
        })
    }
}

fn prerequisite_range(range: &str) -> VersionReq {
    VersionReq::parse(range).expect("registry validation accepted the range")
}

/// The listed packs with what this workspace already has.
pub async fn solution_pack_catalog(
    repository: &AttricatRepository,
    sources: &SolutionPackSources,
) -> Result<Vec<SolutionPackCatalogEntry>, RepositoryError> {
    let packs = listed_packs(sources).await?;
    let installed = InstalledPacks::read(repository).await?;
    let names: BTreeMap<&str, &str> = packs
        .iter()
        .map(|pack| (pack.id.as_str(), pack.name.as_str()))
        .collect();
    Ok(packs
        .iter()
        .map(|pack| {
            let release = pack.latest_compatible(None);
            SolutionPackCatalogEntry {
                id: pack.id.clone(),
                name: pack.name.clone(),
                description: pack.description.clone(),
                has_icon: pack.icon_path().is_some(),
                repository: pack.repository.clone(),
                default_prefix: pack.default_prefix.clone(),
                sample_data: pack.sample_data,
                version: release.map(|release| release.version.clone()),
                prerequisites: release
                    .map(|release| release.prerequisites.as_slice())
                    .unwrap_or_default()
                    .iter()
                    .map(|prerequisite| CatalogPrerequisite {
                        id: prerequisite.id.clone(),
                        name: names
                            .get(prerequisite.id.as_str())
                            .unwrap_or(&prerequisite.id.as_str())
                            .to_string(),
                        installed: installed.satisfies(
                            &prerequisite.id,
                            &prerequisite_range(&prerequisite.version),
                        ),
                    })
                    .collect(),
                installed: installed.newest(&pack.id),
            }
        })
        .collect())
}

type ChosenRelease<'a> = (&'a DiscoveredSolutionPack, &'a ReviewedSolutionPackVersion);

/// Orders `pack_id` after every prerequisite the workspace does not have yet.
fn resolve_chain<'a>(
    packs: &'a [DiscoveredSolutionPack],
    installed: &InstalledPacks,
    pack_id: &str,
    range: Option<&VersionReq>,
    visiting: &mut Vec<String>,
    chain: &mut Vec<ChosenRelease<'a>>,
) -> Result<(), RepositoryError> {
    let not_offered = || RepositoryError::SolutionPackNotOffered {
        pack_id: pack_id.to_owned(),
    };
    if let Some((_, chosen)) = chain.iter().find(|(pack, _)| pack.id == pack_id) {
        // Two packs need this one; the version already chosen must suit both.
        let suits = Version::parse(&chosen.version)
            .is_ok_and(|version| range.is_none_or(|range| range.matches(&version)));
        return if suits { Ok(()) } else { Err(not_offered()) };
    }
    // A cycle could never be installed.
    if visiting.iter().any(|visited| visited == pack_id) {
        return Err(not_offered());
    }
    let pack = packs
        .iter()
        .find(|pack| pack.id == pack_id)
        .ok_or_else(not_offered)?;
    let release = pack.latest_compatible(range).ok_or_else(not_offered)?;
    visiting.push(pack_id.to_owned());
    for prerequisite in &release.prerequisites {
        let range = prerequisite_range(&prerequisite.version);
        if !installed.satisfies(&prerequisite.id, &range) {
            resolve_chain(
                packs,
                installed,
                &prerequisite.id,
                Some(&range),
                visiting,
                chain,
            )?;
        }
    }
    visiting.pop();
    chain.push((pack, release));
    Ok(())
}

/// Resolves what installing a pack takes and plans the first pack, without
/// changing the catalog.
pub async fn review_solution_pack_install(
    repository: &AttricatRepository,
    sources: &SolutionPackSources,
    request: &ReviewSolutionPackInstall,
) -> Result<SolutionPackInstall, RepositoryError> {
    let packs = listed_packs(sources).await?;
    let installed = InstalledPacks::read(repository).await?;
    let mut chain = Vec::new();
    resolve_chain(
        &packs,
        &installed,
        &request.pack_id,
        None,
        &mut Vec::new(),
        &mut chain,
    )?;
    let install_packs: Vec<_> = chain
        .iter()
        .map(|(pack, release)| NewSolutionPackInstallPack {
            pack_id: pack.id.clone(),
            name: pack.name.clone(),
            version: release.version.clone(),
            archive_sha256: release.sha256.clone(),
            prefix: request
                .prefixes
                .get(&pack.id)
                .unwrap_or(&pack.default_prefix)
                .clone(),
        })
        .collect();
    let (pack, release) = chain[0];
    let plan = plan_release(
        repository,
        sources,
        pack,
        release,
        &install_packs[0].prefix,
        request.include_sample_data,
    )
    .await?;
    repository
        .create_solution_pack_install(&install_packs, plan.id, request.include_sample_data)
        .await
}

/// Downloads a listed release, checks it, and plans applying it.
async fn plan_release(
    repository: &AttricatRepository,
    sources: &SolutionPackSources,
    pack: &DiscoveredSolutionPack,
    release: &ReviewedSolutionPackVersion,
    prefix: &str,
    include_sample_data: bool,
) -> Result<SolutionPackPlan, RepositoryError> {
    let mismatch = || RepositoryError::SolutionPackReleaseMismatch {
        pack_id: pack.id.clone(),
    };
    let archive = sources
        .packs
        .download(pack, release)
        .await
        .map_err(|error| registry_error(&pack.id, &error))?;
    if hex::encode(Sha256::digest(&archive)) != release.sha256 {
        return Err(mismatch());
    }
    let validated =
        tokio::task::spawn_blocking(move || ValidatedSolutionPack::from_tar_zst(&archive))
            .await
            .expect("solution-pack validation does not panic")
            .map_err(|error| RepositoryError::InvalidSolutionPackPlan(error.to_string()))?;
    if validated.manifest().id != pack.id || validated.manifest().version != release.version {
        return Err(mismatch());
    }
    let official_extensions =
        resolve_official_extensions(repository, sources.extensions.as_ref(), &validated)
            .await
            .map_err(extension_error)?;
    repository
        .create_solution_pack_plan(
            &validated,
            CreateSolutionPackPlanRequest {
                prefix,
                publication: BlueprintPublication::Publish,
                blueprint_mappings: &[],
                asset_mappings: &[],
                context_mappings: &[],
                include_sample_data: include_sample_data && validated.sample_data().is_some(),
                official_extensions: &official_extensions,
                source: SolutionPackPlanSource::Registry {
                    repository: &pack.repository,
                    tag: &release.tag,
                },
            },
            sources.object_store.as_ref(),
        )
        .await
}

fn extension_error(error: SolutionPackExtensionError) -> RepositoryError {
    use crate::extension_installer::ExtensionInstallError;
    match error {
        SolutionPackExtensionError::RegistryUnavailable => {
            RepositoryError::SolutionPackRegistryUnavailable
        }
        SolutionPackExtensionError::ReleaseChanged(_) => RepositoryError::SolutionPackPlanStale,
        SolutionPackExtensionError::Repository(error)
        | SolutionPackExtensionError::Install(ExtensionInstallError::Repository(error)) => error,
        SolutionPackExtensionError::Install(ExtensionInstallError::Storage(_)) => {
            RepositoryError::SolutionPackAssetStorageUnavailable
        }
        error => RepositoryError::SolutionPackExtensionUnusable(error.to_string()),
    }
}

/// Applies every pack of a running install that is not applied yet.
/// `repository` carries the audit context of the person who started it. Safe
/// to repeat: a pack resumes its own plan, and a finished one is left alone.
pub async fn run_solution_pack_install(
    repository: &AttricatRepository,
    sources: &SolutionPackSources,
    install: &SolutionPackInstall,
) -> Result<(), RepositoryError> {
    for (index, pack) in install.packs.iter().enumerate() {
        if matches!(
            pack.state,
            SolutionPackInstallPackState::Completed | SolutionPackInstallPackState::Skipped
        ) {
            continue;
        }
        // Someone may have applied a prerequisite by other means since the
        // review. The pack asked for is always installed.
        let is_prerequisite = index + 1 < install.packs.len();
        if is_prerequisite
            && repository
                .installed_solution_packs()
                .await?
                .iter()
                .any(|(id, version, _)| *id == pack.pack_id && *version == pack.version)
        {
            continue;
        }
        repository.ensure_install_actor_may_manage().await?;
        let (plan_id, accepted) = planned_install_pack(repository, sources, install, pack).await?;
        // A pack planned only now may bring extensions, and permissions for
        // them, that were not part of what the person agreed to.
        if !accepted
            && !repository
                .solution_pack_extension_installs(plan_id)
                .await?
                .is_empty()
        {
            return Err(RepositoryError::SolutionPackInstallReviewNeeded {
                pack_id: pack.pack_id.clone(),
            });
        }
        install_planned_extensions(
            repository,
            sources.object_store.clone(),
            sources.extensions.as_ref(),
            plan_id,
        )
        .await
        .map_err(extension_error)?;
        repository
            .apply_solution_pack_plan(plan_id, sources.object_store.as_ref())
            .await?;
    }
    Ok(())
}

/// The plan to apply for one pack and whether a person accepted it: the one it
/// already has, or a new one when it has none or that one was blocked or ran
/// out before anything was applied.
async fn planned_install_pack(
    repository: &AttricatRepository,
    sources: &SolutionPackSources,
    install: &SolutionPackInstall,
    pack: &SolutionPackInstallPack,
) -> Result<(Uuid, bool), RepositoryError> {
    if let Some(plan_id) = pack.plan_id
        && repository
            .get_solution_pack_plan(plan_id)
            .await?
            .is_some_and(|plan| {
                plan.ready && (pack.application_id.is_some() || plan.expires_at > Utc::now())
            })
    {
        return Ok((plan_id, pack.plan_accepted));
    }
    let packs = listed_packs(sources).await?;
    let (listed, release) = packs
        .iter()
        .find(|listed| listed.id == pack.pack_id)
        .and_then(|listed| {
            let release = listed
                .versions
                .iter()
                .find(|release| release.version == pack.version)?;
            Some((listed, release))
        })
        .ok_or_else(|| RepositoryError::SolutionPackNotOffered {
            pack_id: pack.pack_id.clone(),
        })?;
    if release.sha256 != pack.archive_sha256 {
        return Err(RepositoryError::SolutionPackReleaseMismatch {
            pack_id: pack.pack_id.clone(),
        });
    }
    let plan = plan_release(
        repository,
        sources,
        listed,
        release,
        &pack.prefix,
        install.include_sample_data,
    )
    .await?;
    repository
        .set_solution_pack_install_plan(install.id, pack.position, plan.id)
        .await?;
    if plan.ready {
        Ok((plan.id, false))
    } else {
        Err(RepositoryError::SolutionPackPlanNotReady)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packs(entries: &[(&str, &[&str])]) -> Vec<DiscoveredSolutionPack> {
        let entries: Vec<_> = entries
            .iter()
            .map(|(id, needs)| {
                serde_json::json!({
                    "id": id, "name": id, "description": id, "repository": "acme/packs",
                    "default_prefix": "p",
                    "versions": [{
                        "version": "1.0.0", "tag": "v1", "asset": "a.tar.zst",
                        "sha256": "a".repeat(64), "host_api": "*", "attricat": "*",
                        "prerequisites": needs.iter()
                            .map(|id| serde_json::json!({"id": id, "version": "^1.0"}))
                            .collect::<Vec<_>>(),
                    }],
                })
            })
            .collect();
        parse_solution_packs(
            &serde_json::to_vec(&serde_json::json!({
                "registry_version": 2, "solution_packs": entries,
            }))
            .unwrap(),
        )
        .unwrap()
    }

    fn chain(
        packs: &[DiscoveredSolutionPack],
        installed: &[(&str, &str)],
        target: &str,
    ) -> Result<Vec<String>, RepositoryError> {
        let installed = InstalledPacks(
            installed
                .iter()
                .map(|(id, version)| (id.to_string(), version.to_string(), Uuid::nil()))
                .collect(),
        );
        let mut chain = Vec::new();
        resolve_chain(packs, &installed, target, None, &mut Vec::new(), &mut chain)?;
        Ok(chain.into_iter().map(|(pack, _)| pack.id.clone()).collect())
    }

    #[test]
    fn prerequisites_come_first_and_once() {
        let packs = packs(&[
            ("supplier", &["parts", "plm"]),
            ("parts", &["plm"]),
            ("plm", &[]),
        ]);
        assert_eq!(
            chain(&packs, &[], "supplier").unwrap(),
            ["plm", "parts", "supplier"]
        );
        assert_eq!(
            chain(&packs, &[("plm", "1.2.0")], "supplier").unwrap(),
            ["parts", "supplier"]
        );
        // An installed version outside the range does not count.
        assert_eq!(
            chain(&packs, &[("plm", "0.9.0")], "parts").unwrap(),
            ["plm", "parts"]
        );
    }

    #[test]
    fn cycles_and_unlisted_prerequisites_are_not_offered() {
        for packs in [
            packs(&[("a", &["b"]), ("b", &["a"])]),
            packs(&[("a", &["b"])]),
        ] {
            assert!(matches!(
                chain(&packs, &[], "a"),
                Err(RepositoryError::SolutionPackNotOffered { .. })
            ));
        }
    }
}
