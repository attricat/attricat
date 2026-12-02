//! Extension package archives: reading, integrity and the native build record.

use super::*;

impl ExtensionPackage {
    pub fn from_tar_zst(archive: &[u8]) -> Result<Self, ManifestError> {
        // Include tar headers and padding, not just regular-file payloads.
        Self::from_tar_zst_with_expanded_limit(
            archive,
            MAX_EXTENSION_UNPACKED_BYTES
                + (MAX_EXTENSION_ARCHIVE_ENTRIES + 1) * TAR_ENTRY_OVERHEAD_BYTES,
        )
    }

    pub(super) fn from_tar_zst_with_expanded_limit(
        archive: &[u8],
        expanded_limit: usize,
    ) -> Result<Self, ManifestError> {
        if archive.len() > MAX_EXTENSION_ARCHIVE_BYTES {
            return Err(ManifestError::Invalid(
                "extension archive exceeds the compressed size limit".into(),
            ));
        }
        let decoder = zstd::stream::read::Decoder::new(Cursor::new(archive)).map_err(|_| {
            ManifestError::Invalid("extension archive is not valid zstd data".into())
        })?;
        // Tar consumes GNU/PAX metadata and directory payloads before yielding
        // regular entries. Bound the entire decoder so those bytes cannot
        // evade our entry and regular-file size limits.
        let mut tar = tar::Archive::new(decoder.take(expanded_limit as u64 + 1));
        let mut manifest_bytes = None;
        let mut files = BTreeMap::new();
        let mut total_bytes = 0usize;
        let mut entries = tar.entries().map_err(|_| {
            ManifestError::Invalid("extension archive is not valid tar data".into())
        })?;
        for (index, entry) in entries.by_ref().enumerate() {
            if index >= MAX_EXTENSION_ARCHIVE_ENTRIES {
                return Err(ManifestError::Invalid(
                    "extension archive has too many entries".into(),
                ));
            }
            let mut entry = entry.map_err(|_| {
                ManifestError::Invalid("extension archive has an invalid entry".into())
            })?;
            let path = entry
                .path()
                .map_err(|_| {
                    ManifestError::Invalid("extension archive entry path is invalid".into())
                })?
                .to_str()
                .ok_or_else(|| {
                    ManifestError::Invalid("extension archive entry paths must be UTF-8".into())
                })?
                .to_owned();
            if !safe_archive_path(Path::new(&path)) {
                return Err(ManifestError::Invalid(
                    "extension archive has an unsafe entry path".into(),
                ));
            }
            if entry.header().entry_type().is_dir() {
                continue;
            }
            if !entry.header().entry_type().is_file() {
                return Err(ManifestError::Invalid(
                    "extension archive contains a non-file entry".into(),
                ));
            }
            let declared_size = usize::try_from(entry.size()).map_err(|_| {
                ManifestError::Invalid("extension archive entry is too large".into())
            })?;
            if declared_size > MAX_EXTENSION_UNPACKED_BYTES
                || total_bytes.saturating_add(declared_size) > MAX_EXTENSION_UNPACKED_BYTES
            {
                return Err(ManifestError::Invalid(
                    "extension archive exceeds the unpacked size limit".into(),
                ));
            }
            let mut bytes = Vec::with_capacity(declared_size);
            entry
                .by_ref()
                .take(declared_size as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| {
                    ManifestError::Invalid("extension archive entry could not be read".into())
                })?;
            if bytes.len() != declared_size {
                return Err(ManifestError::Invalid(
                    "extension archive entry size is invalid".into(),
                ));
            }
            total_bytes += bytes.len();
            if path == "manifest.json" {
                if manifest_bytes.replace(bytes).is_some() {
                    return Err(ManifestError::Invalid(
                        "extension archive contains multiple manifest.json files".into(),
                    ));
                }
            } else if files.insert(path.clone(), bytes).is_some() {
                return Err(ManifestError::Invalid(
                    "extension archive contains duplicate file paths".into(),
                ));
            }
        }
        let mut decoder = tar.into_inner();
        let mut trailing = [0u8; 8192];
        loop {
            let count = decoder.read(&mut trailing).map_err(|_| {
                ManifestError::Invalid("extension archive could not be decompressed".into())
            })?;
            if count == 0 {
                break;
            }
            if trailing[..count].iter().any(|byte| *byte != 0) {
                return Err(ManifestError::Invalid(
                    "extension archive contains data after the tar end marker".into(),
                ));
            }
        }
        if decoder.limit() == 0 {
            return Err(ManifestError::Invalid(
                "extension archive exceeds the expanded size limit".into(),
            ));
        }
        let manifest_bytes = manifest_bytes.ok_or_else(|| {
            ManifestError::Invalid("extension archive must contain manifest.json".into())
        })?;
        let manifest: Manifest = serde_json::from_slice(&manifest_bytes).map_err(|error| {
            ManifestError::Invalid(format!(
                "manifest.json is not valid for this version of Attricat: {error}"
            ))
        })?;
        manifest.validate(SUPPORTED_HOST_API)?;
        if let Some(native) = manifest.native_artifact() {
            validate_native_build_record(native, &files)?;
            if files
                .get(&native.path)
                .is_some_and(|bytes| bytes.len() > MAX_NATIVE_ARTIFACT_BYTES)
            {
                return Err(ManifestError::Invalid(format!(
                    "client_native artifact '{}' exceeds {MAX_NATIVE_ARTIFACT_BYTES} bytes",
                    native.id
                )));
            }
        }
        if let Some(server) = manifest.artifacts.iter().find(|artifact| {
            artifact.kind == ArtifactKind::ServerWasm
                && files
                    .get(&artifact.path)
                    .is_some_and(|bytes| bytes.len() > MAX_SERVER_COMPONENT_BYTES)
        }) {
            return Err(ManifestError::Invalid(format!(
                "server_wasm artifact '{}' exceeds {MAX_SERVER_COMPONENT_BYTES} bytes",
                server.id
            )));
        }
        let artifacts = manifest
            .artifacts
            .iter()
            .map(|artifact| {
                files
                    .get(&artifact.path)
                    .map(|bytes| (artifact.path.clone(), bytes.clone()))
                    .ok_or_else(|| {
                        ManifestError::Invalid(format!("artifact '{}' is missing", artifact.path))
                    })
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            manifest,
            artifacts,
        })
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn artifacts(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.artifacts
            .iter()
            .map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
    }
}

/// A native bundle must have been built against a UI kit version its range
/// accepts and this host draws: no newer than the negotiated version.
pub(super) fn validate_native_build_record(
    artifact: &Artifact,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<(), ManifestError> {
    let path = format!("{}{NATIVE_BUILD_RECORD_SUFFIX}", artifact.path);
    let record: NativeBuildRecord = files
        .get(&path)
        .and_then(|bytes| serde_json::from_slice(bytes).ok())
        .ok_or_else(|| {
            ManifestError::Invalid(format!(
                "client_native artifact '{}' requires its build record '{path}'",
                artifact.id
            ))
        })?;
    let built = Version::parse(&record.ui_kit).map_err(|_| {
        ManifestError::Invalid(format!(
            "build record '{path}' ui_kit must be a SemVer version"
        ))
    })?;
    let range = artifact.ui_kit.as_deref().unwrap_or_default();
    let fits = VersionReq::parse(range).is_ok_and(|range| range.matches(&built))
        && negotiated_ui_kit(range).is_some_and(|negotiated| built <= negotiated);
    if !fits {
        return Err(ManifestError::Invalid(format!(
            "client_native artifact '{}' was built against UI kit {built}, which its ui_kit range or this host does not support",
            artifact.id
        )));
    }
    Ok(())
}

pub(super) fn safe_archive_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}
