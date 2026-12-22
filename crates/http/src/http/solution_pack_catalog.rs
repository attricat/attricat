//! The solution packs the deployment operator offers for installation through
//! the operator API. The operator reviews each archive and places it, with a
//! `catalog.json` index, in the directory `SOLUTION_PACK_CATALOG_DIR` names.
//! The archives are read and validated once, at startup, so an install never
//! fetches anything and a broken catalog stops the server instead of failing
//! a signup later.

use std::{
    collections::{BTreeMap, HashSet},
    path::{Component, Path},
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::solution_packs::{
    MAX_SOLUTION_PACK_ARCHIVE_BYTES, ValidatedSolutionPack, validate_plan_prefix,
};

/// The index file inside the catalog directory.
pub const SOLUTION_PACK_CATALOG_FILE: &str = "catalog.json";
const CATALOG_FORMAT_VERSION: u32 = 1;
const MAX_CATALOG_PACKS: usize = 100;
const MAX_PACK_NAME_CHARS: usize = 120;
const ARCHIVE_SUFFIX: &str = ".tar.zst";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogIndex {
    format_version: u32,
    solution_packs: Vec<CatalogIndexEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogIndexEntry {
    /// File name of the archive, in the catalog directory.
    archive: String,
    /// Code prefix of the blueprints and contexts the pack creates.
    prefix: String,
    names: PackNames,
}

/// A pack's name in each language of the web app.
#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackNames {
    pub en: String,
    pub pl: String,
}

/// One pack the operator offers.
pub struct CatalogPack {
    pub names: PackNames,
    pub prefix: String,
    pub pack: Arc<ValidatedSolutionPack>,
}

impl CatalogPack {
    pub fn id(&self) -> &str {
        &self.pack.manifest().id
    }

    pub fn version(&self) -> &str {
        &self.pack.manifest().version
    }

    pub fn has_sample_data(&self) -> bool {
        self.pack.sample_data().is_some()
    }
}

/// The offered packs by ID, and the operator installs this process is
/// applying. Empty unless the deployment configures a catalog.
#[derive(Clone, Default)]
pub struct SolutionPackCatalog {
    packs: Arc<BTreeMap<String, CatalogPack>>,
    applying: Arc<Mutex<HashSet<Uuid>>>,
}

impl SolutionPackCatalog {
    /// Reads and validates the catalog in `directory`.
    pub fn load(directory: &Path) -> Result<Self, String> {
        let index_path = directory.join(SOLUTION_PACK_CATALOG_FILE);
        let index = std::fs::read(&index_path)
            .map_err(|error| format!("cannot read {}: {error}", index_path.display()))?;
        let index: CatalogIndex = serde_json::from_slice(&index)
            .map_err(|error| format!("invalid {}: {error}", index_path.display()))?;
        if index.format_version != CATALOG_FORMAT_VERSION {
            return Err(format!(
                "{SOLUTION_PACK_CATALOG_FILE} format_version must be {CATALOG_FORMAT_VERSION}"
            ));
        }
        if index.solution_packs.len() > MAX_CATALOG_PACKS {
            return Err(format!(
                "{SOLUTION_PACK_CATALOG_FILE} lists more than {MAX_CATALOG_PACKS} packs"
            ));
        }
        let mut packs = BTreeMap::new();
        for entry in index.solution_packs {
            let pack = load_entry(directory, entry)?;
            let id = pack.id().to_owned();
            if packs.insert(id.clone(), pack).is_some() {
                return Err(format!(
                    "{SOLUTION_PACK_CATALOG_FILE} lists solution pack '{id}' more than once"
                ));
            }
        }
        Ok(Self {
            packs: Arc::new(packs),
            applying: Arc::default(),
        })
    }

    pub fn get(&self, id: &str) -> Option<&CatalogPack> {
        self.packs.get(id)
    }

    /// Offered packs, by ID.
    pub fn packs(&self) -> impl Iterator<Item = &CatalogPack> {
        self.packs.values()
    }

    /// Marks an application as being applied by this process. `None` when it
    /// already is, so one process never runs the same application twice.
    pub(super) fn begin_applying(&self, application_id: Uuid) -> Option<ApplyingGuard> {
        self.applying
            .lock()
            .expect("the applying set is never poisoned")
            .insert(application_id)
            .then(|| ApplyingGuard {
                applying: self.applying.clone(),
                application_id,
            })
    }
}

/// Removes its application from the applying set when dropped.
pub(super) struct ApplyingGuard {
    applying: Arc<Mutex<HashSet<Uuid>>>,
    application_id: Uuid,
}

impl Drop for ApplyingGuard {
    fn drop(&mut self) {
        if let Ok(mut applying) = self.applying.lock() {
            applying.remove(&self.application_id);
        }
    }
}

fn load_entry(directory: &Path, entry: CatalogIndexEntry) -> Result<CatalogPack, String> {
    let file = &entry.archive;
    let mut components = Path::new(file).components();
    if !matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    ) || !file.ends_with(ARCHIVE_SUFFIX)
    {
        return Err(format!(
            "catalog archive '{file}' must be a file name in the catalog directory ending in {ARCHIVE_SUFFIX}"
        ));
    }
    validate_plan_prefix(&entry.prefix)
        .map_err(|error| format!("catalog archive '{file}': {error}"))?;
    for name in [&entry.names.en, &entry.names.pl] {
        let length = name.trim().chars().count();
        if length == 0 || length > MAX_PACK_NAME_CHARS {
            return Err(format!(
                "catalog archive '{file}': each name must be 1 to {MAX_PACK_NAME_CHARS} characters"
            ));
        }
    }
    let path = directory.join(file);
    let size = std::fs::metadata(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?
        .len();
    if size > MAX_SOLUTION_PACK_ARCHIVE_BYTES as u64 {
        return Err(format!(
            "{} is larger than {MAX_SOLUTION_PACK_ARCHIVE_BYTES} bytes",
            path.display()
        ));
    }
    let archive =
        std::fs::read(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let pack = ValidatedSolutionPack::from_tar_zst(&archive)
        .map_err(|error| format!("invalid solution pack {}: {error}", path.display()))?;
    Ok(CatalogPack {
        names: PackNames {
            en: entry.names.en.trim().to_owned(),
            pl: entry.names.pl.trim().to_owned(),
        },
        prefix: entry.prefix,
        pack: Arc::new(pack),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::InterfaceLanguage;

    #[test]
    fn names_cover_every_interface_language() {
        let names = serde_json::to_value(PackNames {
            en: "Name".into(),
            pl: "Nazwa".into(),
        })
        .unwrap();
        let mut keys = names
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>();
        keys.sort_unstable();
        let mut languages = InterfaceLanguage::ALL.map(InterfaceLanguage::as_str);
        languages.sort_unstable();
        assert_eq!(keys, languages);
    }

    #[test]
    fn archive_names_cannot_leave_the_directory() {
        let directory = Path::new("/nonexistent");
        for archive in [
            "../pack.tar.zst",
            "sub/pack.tar.zst",
            "/pack.tar.zst",
            "pack.zip",
        ] {
            let error = load_entry(
                directory,
                CatalogIndexEntry {
                    archive: archive.into(),
                    prefix: "pack".into(),
                    names: PackNames {
                        en: "Pack".into(),
                        pl: "Pakiet".into(),
                    },
                },
            )
            .err()
            .unwrap();
            assert!(error.contains("must be a file name"), "{archive}: {error}");
        }
    }

    #[test]
    fn applying_an_application_twice_waits_for_the_first() {
        let catalog = SolutionPackCatalog::default();
        let id = Uuid::new_v4();
        let first = catalog.begin_applying(id).unwrap();
        assert!(catalog.begin_applying(id).is_none());
        drop(first);
        assert!(catalog.begin_applying(id).is_some());
    }
}
