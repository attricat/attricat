//! Records as CSV in exactly the form an import reads: one column per
//! attribute a column can fill, headed by its code, plus `code@context`
//! columns for the contexts the records have values of their own in.
//! Relationships name their targets as the import's suggested mapping
//! matches them, one target per line.

use std::collections::{BTreeSet, HashMap};

use attricat_domain::model::{CSV_MULTI_VALUE_SEPARATOR, CsvSeparator, RelationshipMatch};
use attricat_domain::value_type::ValueType;
use uuid::Uuid;

use super::cells::format_scalar;
use super::context_id;
use super::csv_text::CsvWriter;
use super::mapping::column_header;
use super::targets::TargetSet;
use crate::repository::record_values::{RecordState, Selection, load_records};
use crate::repository::{AttricatRepository, AuthorizationActor, RepositoryError};

/// Records whose values one query reads.
const EXPORT_PAGE: usize = 1000;

struct ExportColumn {
    attribute: usize,
    context_id: Uuid,
}

impl AttricatRepository {
    /// `record_ids`, in order, as a CSV file. Relationship targets
    /// `actor` may not read are left out.
    pub async fn export_records_csv(
        &self,
        actor: AuthorizationActor,
        blueprint_code: &str,
        record_ids: &[Uuid],
        separator: CsvSeparator,
    ) -> Result<String, RepositoryError> {
        self.records_csv(Some(actor), blueprint_code, record_ids, separator)
            .await
    }

    /// [`Self::export_records_csv`] for the whole workspace's export, which
    /// reads every record and every relationship target.
    pub(crate) async fn export_records_csv_unfiltered(
        &self,
        blueprint_code: &str,
        record_ids: &[Uuid],
        separator: CsvSeparator,
    ) -> Result<String, RepositoryError> {
        self.records_csv(None, blueprint_code, record_ids, separator)
            .await
    }

    async fn records_csv(
        &self,
        actor: Option<AuthorizationActor>,
        blueprint_code: &str,
        record_ids: &[Uuid],
        separator: CsvSeparator,
    ) -> Result<String, RepositoryError> {
        let repository = match actor {
            Some(actor) => self.clone().with_authorization_actor(actor),
            None => self.clone(),
        };
        let target = repository.import_target(blueprint_code).await?;
        let default_context_id = context_id(&target.contexts, None)?;
        let codes: Vec<String> = target
            .attributes
            .iter()
            .map(|attribute| attribute.code.clone())
            .collect();
        let mut records = HashMap::new();
        let mut connection = repository.pool.acquire().await?;
        for page in record_ids.chunks(EXPORT_PAGE) {
            records.extend(
                load_records(
                    &mut connection,
                    repository.workspace_id.0,
                    Selection::Records(page),
                    Some(&codes),
                    RecordState::After,
                )
                .await?,
            );
        }
        drop(connection);
        // Only records of this blueprint, in the order asked for.
        let ordered: Vec<_> = record_ids
            .iter()
            .filter_map(|id| records.get(id))
            .filter(|record| record.blueprint_id == target.blueprint.blueprint.id)
            .collect();

        let mut columns = Vec::new();
        for (index, attribute) in target.attributes.iter().enumerate() {
            columns.push(ExportColumn {
                attribute: index,
                context_id: default_context_id,
            });
            if !attribute.contextual {
                continue;
            }
            let contexts: BTreeSet<(String, Uuid)> = ordered
                .iter()
                .filter_map(|record| record.attributes.get(&attribute.code))
                .flat_map(|values| values.by_context.keys())
                .filter(|context| **context != default_context_id)
                .map(|context| (target.contexts.code(*context), *context))
                .collect();
            columns.extend(contexts.into_iter().map(|(_, context_id)| ExportColumn {
                attribute: index,
                context_id,
            }));
        }

        let relationships = repository.relationship_targets(&target.attributes).await?;
        let mut names: HashMap<String, HashMap<Uuid, String>> = HashMap::new();
        for attribute in target
            .attributes
            .iter()
            .filter(|attribute| attribute.is_relationship())
        {
            let mut ids: Vec<Uuid> = ordered
                .iter()
                .filter_map(|record| record.attributes.get(&attribute.code))
                .flat_map(|values| values.by_context.values())
                .flat_map(|direct| direct.value.as_array().cloned().unwrap_or_default())
                .filter_map(|id| id.as_str().and_then(|id| id.parse().ok()))
                .collect();
            ids.sort_unstable();
            ids.dedup();
            if let Some(actor) = actor {
                let readable = repository.readable_records(actor, &ids).await?;
                ids.retain(|id| readable.contains(id));
            }
            let set = relationships
                .get(&attribute.code)
                .cloned()
                .unwrap_or(TargetSet {
                    families: Vec::new(),
                });
            let matching: RelationshipMatch = set.default_match();
            names.insert(
                attribute.code.clone(),
                repository
                    .target_names(&set, matching, &ids, default_context_id)
                    .await?,
            );
        }

        let mut writer = CsvWriter::new(separator);
        let header: Vec<String> = columns
            .iter()
            .map(|column| {
                let attribute = &target.attributes[column.attribute];
                let context = target.contexts.code(column.context_id);
                column_header(&attribute.code, Some(&context))
            })
            .collect();
        writer.write_row(&header);
        for record in ordered {
            let row: Vec<String> = columns
                .iter()
                .map(|column| {
                    let attribute = &target.attributes[column.attribute];
                    let Some(direct) = record
                        .attributes
                        .get(&attribute.code)
                        .filter(|values| !values.record_scoped)
                        .and_then(|values| values.by_context.get(&column.context_id))
                    else {
                        return String::new();
                    };
                    if attribute.value_type == ValueType::Relationship {
                        let names = &names[&attribute.code];
                        let mut targets: Vec<String> = direct
                            .value
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|id| id.as_str()?.parse::<Uuid>().ok())
                            .filter_map(|id| names.get(&id).cloned())
                            .collect();
                        // Relationship targets are a set, listed in record ID
                        // order, and an import gives its records new IDs.
                        // Sorting by the names written keeps a cell the same
                        // after the file is imported into another workspace.
                        targets.sort_unstable();
                        targets.join(&CSV_MULTI_VALUE_SEPARATOR.to_string())
                    } else {
                        format_scalar(attribute.value_type, &direct.value, direct.exact.as_deref())
                    }
                })
                .collect();
            writer.write_row(&row);
        }
        Ok(writer.finish())
    }
}
