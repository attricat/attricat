//! First-party extensions every workspace gets without an administrator
//! installing them.
//!
//! A workspace is given each one once: it is installed, granted and enabled,
//! and from then on belongs to the workspace's administrators, who can
//! configure, disable or remove it. Code comes only from the official
//! registry, in a reviewed version range, and is granted only the permissions
//! listed here, so a later release cannot give itself more.

use std::{collections::HashSet, sync::Arc};

use semver::{Version, VersionReq};
use thiserror::Error;

use crate::{
    extension_installer::{ExtensionInstallError, ExtensionInstaller},
    extension_registry::{DiscoveredRelease, RegistryError, release_version},
    extensions::{ExtensionPackage, Manifest, ManifestError},
    repository::{
        AttricatRepository, ExtensionState, GRANT_KIND_CAPABILITY, InstalledExtension,
        RepositoryError, SystemRepository, required_extension_grants,
    },
    solution_pack_extensions::OfficialExtensionReleases,
    storage::ObjectStore,
};

/// An extension installed by default, with everything it may be granted.
#[derive(Clone, Copy, Debug)]
pub struct DefaultExtension {
    pub id: &'static str,
    /// The versions that may be installed by default, as a semver range.
    pub versions: &'static str,
    pub permissions: &'static [&'static str],
}

/// Record import and export as CSV files.
pub const CSV_EXTENSION: DefaultExtension = DefaultExtension {
    id: "attricat-connector-csv",
    versions: "^2.0",
    permissions: &[
        "attricat.read",
        "attricat.write",
        "artifacts.read",
        "artifacts.write",
        "client.action_dialog",
        "client.explorer_action",
        "client.explorer_bulk_action",
        "client.files.upload",
        "client.operations.cancel",
        "client.operations.read",
        "client.operations.start",
    ],
};

pub const DEFAULT_EXTENSIONS: &[DefaultExtension] = &[CSV_EXTENSION];

#[derive(Debug, Error)]
pub enum DefaultExtensionError {
    #[error(transparent)]
    Registry(#[from] RegistryError),
    #[error("the official registry offers no release of '{0}' in its default range")]
    NoRelease(&'static str),
    #[error("release {tag} of '{extension_id}' cannot be installed by default: {reason}")]
    InvalidRelease {
        extension_id: &'static str,
        tag: String,
        reason: String,
    },
    #[error(transparent)]
    Install(#[from] ExtensionInstallError),
    #[error(transparent)]
    Repository(#[from] RepositoryError),
}

/// The release chosen for this pass, unpacked again for each workspace.
struct DefaultRelease {
    release: DiscoveredRelease,
    version: Version,
    archive: Vec<u8>,
}

/// Gives `extension` to every workspace that has not had it yet. A workspace
/// that fails is logged and tried again by the next pass. An error means no
/// release could be read, so no workspace was touched.
pub async fn provide_default_extension(
    repository: &SystemRepository,
    object_store: &Arc<dyn ObjectStore>,
    releases: &dyn OfficialExtensionReleases,
    extension: &DefaultExtension,
) -> Result<(), DefaultExtensionError> {
    let workspaces = repository
        .workspaces_awaiting_default_extension(extension.id)
        .await?;
    if workspaces.is_empty() {
        return Ok(());
    }
    let release = default_release(releases, extension).await?;
    for workspace_id in workspaces {
        if let Err(error) = provide_in_workspace(
            &repository.for_workspace(workspace_id),
            object_store,
            extension,
            &release,
        )
        .await
        {
            tracing::error!(%workspace_id, extension_id = extension.id, %error, "could not install a default extension");
        }
    }
    Ok(())
}

async fn default_release(
    releases: &dyn OfficialExtensionReleases,
    extension: &DefaultExtension,
) -> Result<DefaultRelease, DefaultExtensionError> {
    let range = VersionReq::parse(extension.versions).expect("default version ranges are valid");
    let (version, release) = releases
        .releases(extension.id)
        .await?
        .into_iter()
        .filter_map(|release| Some((release_version(&release.tag_name)?, release)))
        .filter(|(version, _)| range.matches(version))
        .max_by(|left, right| left.0.cmp(&right.0))
        .ok_or(DefaultExtensionError::NoRelease(extension.id))?;
    let archive = releases.download(&release).await?;
    let invalid = |reason: String| DefaultExtensionError::InvalidRelease {
        extension_id: extension.id,
        tag: release.tag_name.clone(),
        reason,
    };
    let package = unpack(archive.clone())
        .await
        .map_err(|error| invalid(error.to_string()))?;
    let manifest = package.manifest();
    if manifest.attricat.id != extension.id
        || Version::parse(&manifest.version).ok().as_ref() != Some(&version)
    {
        return Err(invalid(
            "its manifest names another extension or version".into(),
        ));
    }
    if let Some((_, grant)) = required_extension_grants(manifest)
        .into_iter()
        .find(|(kind, id)| {
            *kind != GRANT_KIND_CAPABILITY || !extension.permissions.contains(&id.as_str())
        })
    {
        return Err(invalid(format!(
            "it requires '{grant}', which it is not given by default"
        )));
    }
    Ok(DefaultRelease {
        release,
        version,
        archive,
    })
}

async fn provide_in_workspace(
    repository: &AttricatRepository,
    object_store: &Arc<dyn ObjectStore>,
    extension: &DefaultExtension,
    release: &DefaultRelease,
) -> Result<(), DefaultExtensionError> {
    // Whether an earlier pass stopped halfway, so a disabled installation is
    // this installer's to finish and not an administrator's choice.
    let resumed = repository.begin_default_extension(extension.id).await?;
    let installer = ExtensionInstaller::new(repository.clone(), object_store.clone());
    let source = format!("{}@{}", release.release.source, release.release.tag_name);
    let installed = match repository.installed_extension(extension.id).await {
        Ok(installed) => Some(installed),
        Err(RepositoryError::NotFound(_)) => None,
        Err(error) => return Err(error.into()),
    };
    let finish = match &installed {
        None => {
            installer
                .install_package(&source, package(release).await?)
                .await?;
            true
        }
        // An enabled older release cannot do what this version relies on.
        Some(installed) if installed.state == ExtensionState::Enabled => {
            let older = outdated(installed, &release.version);
            if older {
                installer
                    .upgrade_package(&source, package(release).await?)
                    .await?;
            }
            older
        }
        Some(installed) => resumed && installed.state == ExtensionState::Disabled,
    };
    if finish {
        grant_and_enable(repository, extension.id).await?;
    }
    repository.complete_default_extension(extension.id).await?;
    Ok(())
}

fn outdated(installed: &InstalledExtension, version: &Version) -> bool {
    Version::parse(&installed.version).is_ok_and(|installed| installed < *version)
}

/// Grants what the installed release requires, which [`default_release`] has
/// checked, and enables it unless an upgrade left it enabled.
async fn grant_and_enable(
    repository: &AttricatRepository,
    extension_id: &str,
) -> Result<(), RepositoryError> {
    let installed = repository.installed_extension(extension_id).await?;
    let manifest = serde_json::from_value::<Manifest>(installed.manifest)
        .map_err(|error| RepositoryError::InvalidExtension(error.to_string()))?;
    let granted: HashSet<_> = repository
        .extension_grants(extension_id)
        .await?
        .into_iter()
        .map(|grant| (grant.grant_kind, grant.grant_id))
        .collect();
    for (kind, id) in required_extension_grants(&manifest) {
        if !granted.contains(&(kind.to_owned(), id.clone())) {
            repository.grant_extension(extension_id, kind, &id).await?;
        }
    }
    if installed.state != ExtensionState::Enabled {
        repository.enable_extension(extension_id).await?;
    }
    Ok(())
}

async fn package(release: &DefaultRelease) -> Result<ExtensionPackage, ExtensionInstallError> {
    Ok(unpack(release.archive.clone()).await?)
}

/// Decompresses and validates an archive off the async executor.
async fn unpack(archive: Vec<u8>) -> Result<ExtensionPackage, ManifestError> {
    tokio::task::spawn_blocking(move || ExtensionPackage::from_tar_zst(&archive))
        .await
        .expect("extension unpacking does not panic")
}
