use std::fs;
use std::path::{Path, PathBuf};

use clap::Subcommand;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::cli::{LIST_ITEMS_FIELD, SourceInput};
use serde_json::json;

use crate::error::CliError;
use crate::input::read_source;
use crate::transport::{Api, flag, persist_temporary_file, segment, temporary_file, with_query};

/// The removal disposition that archives a removed attribute's values.
const ARCHIVE_DISPOSITION: &str = "archive";

#[derive(Subcommand)]
pub(crate) enum BlueprintCommand {
    List {
        #[arg(long)]
        include_drafts: bool,
        /// Also list archived blueprints, which take no new records.
        #[arg(long)]
        include_archived: bool,
    },
    Create(SourceInput),
    CreateVersion {
        blueprint_id: Uuid,
        #[command(flatten)]
        source: SourceInput,
    },
    /// Run every save check on a definition without storing it. With
    /// `--blueprint-id`, check it as that blueprint's next revision.
    Validate {
        #[arg(long)]
        blueprint_id: Option<Uuid>,
        #[command(flatten)]
        source: SourceInput,
    },
    Publish {
        blueprint_id: Uuid,
        version: i64,
    },
    Get {
        blueprint_id: Uuid,
    },
    /// Stop offering a record blueprint for new records and as a choice; its
    /// records stay readable and editable. Refused while published
    /// blueprints relate to it or own its records.
    Archive {
        blueprint_id: Uuid,
    },
    /// Offer an archived blueprint again.
    Restore {
        blueprint_id: Uuid,
    },
    GetVersion {
        blueprint_id: Uuid,
        version: i64,
    },
    Catalogue,
    ListVersions {
        blueprint_id: Uuid,
    },
    PublishRecords {
        blueprint_id: Uuid,
        version: i64,
        #[arg(long)]
        context_id: Uuid,
    },
    PublishRecordsAll {
        blueprint_id: Uuid,
        version: i64,
    },
    /// Show how a version's safe migration would affect existing records.
    /// A non-empty `blockers` list means `safe-migration-batch` is refused.
    MigrationImpact {
        blueprint_id: Uuid,
        version: i64,
    },
    /// List the blueprint's migration batches and their progress.
    MigrationBatches {
        blueprint_id: Uuid,
    },
    SafeMigrationBatch {
        blueprint_id: Uuid,
        version: i64,
        /// Archive the values of attributes the version removes; required
        /// when `migration-impact` reports `requires_removal_disposition`.
        #[arg(long)]
        archive_removed_values: bool,
    },
    /// List the counters behind the blueprint's generated attributes.
    Sequences {
        blueprint_id: Uuid,
    },
    /// Raise a generated attribute's counter so the next record receives
    /// `next_value`. Counters can never be lowered.
    AdvanceSequence {
        blueprint_id: Uuid,
        attribute_code: String,
        next_value: i64,
        /// The counter period (`2026`, `2026-10` or `2026-10-27`); defaults
        /// to the current one.
        #[arg(long)]
        period: Option<String>,
    },
    Resolve {
        code: String,
        #[arg(long)]
        version: Option<i64>,
        #[arg(long)]
        include_drafts: bool,
    },
    /// Write each blueprint's latest definition to `<DIR>/<code>.yaml`, exactly
    /// as stored, so a repository can keep blueprints edited in the web app
    /// under version control. Files of other blueprints are left alone.
    Pull {
        /// Directory to write into; created when missing.
        #[arg(long, default_value = "blueprints")]
        dir: PathBuf,
        /// Pull only this blueprint; repeat for several. Defaults to all.
        #[arg(long = "code", value_name = "CODE")]
        codes: Vec<String>,
        /// Pull the latest revision even when it is an unpublished draft.
        #[arg(long)]
        include_drafts: bool,
        /// Write nothing; exit with status 7 when a file is missing or differs.
        #[arg(long)]
        check: bool,
    },
}

/// A blueprint revision as `GET /blueprints` lists it, reduced to what a
/// pull writes.
#[derive(Debug, Deserialize)]
pub(crate) struct ListedBlueprint {
    pub(crate) code: String,
    pub(crate) version: i64,
    pub(crate) status: String,
    pub(crate) definition: String,
}

/// What pulling one blueprint does to its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum PullChange {
    Created,
    Updated,
    Unchanged,
}

impl PullChange {
    fn writes(self) -> bool {
        self != Self::Unchanged
    }
}

#[derive(Debug)]
pub(crate) struct PullEntry<'a> {
    pub(crate) blueprint: &'a ListedBlueprint,
    pub(crate) path: PathBuf,
    pub(crate) change: PullChange,
}

/// The extension of pulled definition files.
const DEFINITION_EXTENSION: &str = "yaml";

/// Blueprint codes are ASCII letters, digits, hyphens and underscores, which
/// keeps each file inside the pull directory.
fn is_blueprint_code(code: &str) -> bool {
    !code.is_empty()
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Decides, for each listed blueprint `codes` selects (all when empty),
/// which file it goes to and whether that file changes. Fails when a
/// requested code is not listed.
pub(crate) fn plan_pull<'a>(
    blueprints: &'a [ListedBlueprint],
    codes: &[String],
    dir: &Path,
) -> Result<Vec<PullEntry<'a>>, CliError> {
    if let Some(missing) = codes
        .iter()
        .find(|code| !blueprints.iter().any(|blueprint| &blueprint.code == *code))
    {
        return Err(CliError::Input(format!(
            "no blueprint has the code {missing}; pass --include-drafts for one that is not published"
        )));
    }
    let mut entries = Vec::new();
    for blueprint in blueprints
        .iter()
        .filter(|blueprint| codes.is_empty() || codes.contains(&blueprint.code))
    {
        if !is_blueprint_code(&blueprint.code) {
            return Err(CliError::InvalidResponse);
        }
        let path = dir.join(format!("{}.{DEFINITION_EXTENSION}", blueprint.code));
        let change = match fs::read_to_string(&path) {
            Ok(current) if current == blueprint.definition => PullChange::Unchanged,
            Ok(_) => PullChange::Updated,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => PullChange::Created,
            Err(error) => {
                return Err(CliError::Input(format!(
                    "cannot read {}: {error}",
                    path.display()
                )));
            }
        };
        entries.push(PullEntry {
            blueprint,
            path,
            change,
        });
    }
    entries.sort_by(|left, right| left.blueprint.code.cmp(&right.blueprint.code));
    Ok(entries)
}

/// Writes the files `entries` change, each replaced atomically.
fn write_pull(entries: &[PullEntry<'_>], dir: &Path) -> Result<(), CliError> {
    if !entries.iter().any(|entry| entry.change.writes()) {
        return Ok(());
    }
    fs::create_dir_all(dir)
        .map_err(|error| CliError::Input(format!("cannot create {}: {error}", dir.display())))?;
    for entry in entries.iter().filter(|entry| entry.change.writes()) {
        let mut temporary = temporary_file(&entry.path, "definition file")?;
        std::io::Write::write_all(&mut temporary, entry.blueprint.definition.as_bytes()).map_err(
            |error| CliError::Input(format!("cannot write {}: {error}", entry.path.display())),
        )?;
        persist_temporary_file(temporary, &entry.path, "definition file")?;
    }
    Ok(())
}

pub(crate) fn pull_summary(entries: &[PullEntry<'_>], dir: &Path, check: bool) -> String {
    let changed = entries.iter().filter(|entry| entry.change.writes()).count();
    json!({
        "directory": dir,
        "check": check,
        "changed": changed,
        "blueprints": entries.iter().map(|entry| json!({
            "code": entry.blueprint.code,
            "version": entry.blueprint.version,
            "status": entry.blueprint.status,
            "path": entry.path,
            "change": entry.change,
        })).collect::<Vec<_>>(),
    })
    .to_string()
}

async fn pull_blueprints(
    api: &Api,
    dir: &Path,
    codes: &[String],
    include_drafts: bool,
    check: bool,
) -> Result<String, CliError> {
    // Archived blueprints keep their definitions under version control too.
    let mut listed = api
        .get_value(&with_query(
            "/blueprints",
            [
                ("include_drafts", flag(include_drafts)),
                ("include_archived", flag(true)),
            ],
        ))
        .await?;
    let blueprints: Vec<ListedBlueprint> = serde_json::from_value(listed[LIST_ITEMS_FIELD].take())
        .map_err(|_| CliError::InvalidResponse)?;
    let entries = plan_pull(&blueprints, codes, dir)?;
    let summary = pull_summary(&entries, dir, check);
    if check {
        if entries.iter().any(|entry| entry.change.writes()) {
            return Err(CliError::Differs { summary });
        }
    } else {
        write_pull(&entries, dir)?;
    }
    Ok(summary)
}

pub(crate) async fn blueprint_command(
    api: &Api,
    command: BlueprintCommand,
) -> Result<String, CliError> {
    match command {
        BlueprintCommand::List {
            include_drafts,
            include_archived,
        } => {
            api.get(&with_query(
                "/blueprints",
                [
                    ("include_drafts", flag(include_drafts)),
                    ("include_archived", flag(include_archived)),
                ],
            ))
            .await
        }
        BlueprintCommand::Create(source) => {
            api.post_json("/blueprints", json!({ "definition": read_source(source)? }))
                .await
        }
        BlueprintCommand::CreateVersion {
            blueprint_id,
            source,
        } => {
            api.post_json(
                &format!("/blueprints/{}/versions", segment(blueprint_id)),
                json!({ "definition": read_source(source)? }),
            )
            .await
        }
        BlueprintCommand::Validate {
            blueprint_id,
            source,
        } => {
            let path = match blueprint_id {
                Some(blueprint_id) => {
                    format!("/blueprints/{}/versions/validate", segment(blueprint_id))
                }
                None => "/blueprints/validate".to_owned(),
            };
            api.post_json(&path, json!({ "definition": read_source(source)? }))
                .await
        }
        BlueprintCommand::Publish {
            blueprint_id,
            version,
        } => {
            api.post(&format!(
                "/blueprints/{}/versions/{version}/publish",
                segment(blueprint_id)
            ))
            .await
        }
        BlueprintCommand::Get { blueprint_id } => {
            api.get(&format!("/blueprints/{}", segment(blueprint_id)))
                .await
        }
        BlueprintCommand::Archive { blueprint_id } => {
            api.post(&format!("/blueprints/{}/archive", segment(blueprint_id)))
                .await
        }
        BlueprintCommand::Restore { blueprint_id } => {
            api.post(&format!("/blueprints/{}/restore", segment(blueprint_id)))
                .await
        }
        BlueprintCommand::GetVersion {
            blueprint_id,
            version,
        } => {
            api.get(&format!(
                "/blueprints/{}/versions/{version}",
                segment(blueprint_id)
            ))
            .await
        }
        BlueprintCommand::Catalogue => api.get("/blueprints/catalog").await,
        BlueprintCommand::ListVersions { blueprint_id } => {
            api.get(&format!("/blueprints/{}/versions", segment(blueprint_id)))
                .await
        }
        BlueprintCommand::PublishRecords {
            blueprint_id,
            version,
            context_id,
        } => {
            api.post_json(
                &format!(
                    "/blueprints/{}/versions/{version}/record-publications",
                    segment(blueprint_id)
                ),
                json!({ "context_id": context_id }),
            )
            .await
        }
        BlueprintCommand::PublishRecordsAll {
            blueprint_id,
            version,
        } => {
            api.post(&format!(
                "/blueprints/{}/versions/{version}/record-publications/publish-all",
                segment(blueprint_id)
            ))
            .await
        }
        BlueprintCommand::MigrationImpact {
            blueprint_id,
            version,
        } => {
            api.get(&format!(
                "/blueprints/{}/versions/{version}/safe-migration-impact",
                segment(blueprint_id)
            ))
            .await
        }
        BlueprintCommand::MigrationBatches { blueprint_id } => {
            api.get(&format!(
                "/blueprints/{}/migration-batches",
                segment(blueprint_id)
            ))
            .await
        }
        BlueprintCommand::SafeMigrationBatch {
            blueprint_id,
            version,
            archive_removed_values,
        } => {
            api.post_json(
                &format!(
                    "/blueprints/{}/versions/{version}/safe-migration-batches",
                    segment(blueprint_id)
                ),
                json!({
                    "removal_disposition": archive_removed_values.then_some(ARCHIVE_DISPOSITION),
                }),
            )
            .await
        }
        BlueprintCommand::Sequences { blueprint_id } => {
            api.get(&format!("/blueprints/{}/sequences", segment(blueprint_id)))
                .await
        }
        BlueprintCommand::AdvanceSequence {
            blueprint_id,
            attribute_code,
            next_value,
            period,
        } => {
            api.post_json(
                &format!(
                    "/blueprints/{}/sequences/{}/advance",
                    segment(blueprint_id),
                    segment(&attribute_code)
                ),
                json!({ "next_value": next_value, "period": period }),
            )
            .await
        }
        BlueprintCommand::Resolve {
            code,
            version: Some(version),
            ..
        } => {
            api.get(&format!(
                "/blueprints/by-code/{}/versions/{version}",
                segment(&code)
            ))
            .await
        }
        BlueprintCommand::Pull {
            dir,
            codes,
            include_drafts,
            check,
        } => pull_blueprints(api, &dir, &codes, include_drafts, check).await,
        BlueprintCommand::Resolve {
            code,
            version: None,
            include_drafts,
        } => {
            api.get(&with_query(
                &format!("/blueprints/by-code/{}", segment(&code)),
                [("include_drafts", flag(include_drafts))],
            ))
            .await
        }
    }
}
