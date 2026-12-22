mod comment;
mod rule;

use std::path::PathBuf;

use clap::{Subcommand, ValueEnum};
use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::cli::{CursorArgs, DEFAULT_LIST_LIMIT, PageArgs};
use crate::commands::extension::connector_job::ExportState;
use crate::error::CliError;
use crate::input::{
    form_update_body, json_array_argument, json_array_input, json_object_input,
    json_string_array_input, values_body_from_file,
};
use crate::transport::{Api, segment, with_query};
use comment::{CommentCommand, comment_command};
use rule::{RecordRuleCommand, record_rule_command};

/// What `record get --include` adds: the records that are part of it.
const OWNED_RECORDS_INCLUDE: &str = "owned_records";
/// The record inside a record form response.
const RECORD_FIELD: &str = "record";

/// A migration preview's status when the record can migrate as it is.
const MIGRATION_READY: &str = "ready";
/// A migration preview's status when the caller must supply remediation.
const MIGRATION_NEEDS_INPUT: &str = "needs_input";
/// A migration preview's status when the record cannot migrate.
const MIGRATION_BLOCKED: &str = "blocked";

/// Records `migrate-bulk` reads per search page.
const MIGRATE_BULK_PAGE_SIZE: u32 = 100;

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum SortDirection {
    Asc,
    Desc,
}

impl SortDirection {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Asc => "asc",
            Self::Desc => "desc",
        }
    }
}

/// Records by their unresolved rule findings.
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum DataQuality {
    /// At least one open finding.
    Open,
    /// Unresolved findings, every one acknowledged.
    Acknowledged,
    /// No unresolved findings.
    Clean,
}

impl DataQuality {
    fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Acknowledged => "acknowledged",
            Self::Clean => "clean",
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum RecordCommand {
    Create {
        #[arg(long)]
        blueprint: String,
        #[arg(long)]
        version: Option<i64>,
        #[arg(long)]
        values: Option<PathBuf>,
        #[arg(long)]
        context_id: Option<Uuid>,
        /// JSON array of staged files to attach, or a file containing it:
        /// `[{"attribute_code": "...", "context_id": null, "file_ids": [...]}]`
        /// with IDs from `file stage-upload`.
        #[arg(long)]
        files: Option<String>,
        /// JSON array of agent/operator-owned tags.
        #[arg(long)]
        system_tags: Option<String>,
        /// JSON object of agent/operator-owned metadata.
        #[arg(long)]
        system_metadata: Option<String>,
    },
    Get {
        record_id: Uuid,
        /// `owned_records`: return the record's form with the records that
        /// are part of it, such as an order's lines, nested as deep as they
        /// go.
        #[arg(long, value_parser = [OWNED_RECORDS_INCLUDE])]
        include: Option<String>,
    },
    Delete {
        record_id: Uuid,
    },
    /// Apply create, update and delete operations to several records
    /// atomically: all succeed or none do.
    Batch {
        /// JSON array of batch operations, or a file containing it.
        #[arg(long)]
        operations: String,
    },
    List {
        #[arg(long)]
        blueprint: String,
        #[arg(long)]
        related_from: Uuid,
        #[arg(long)]
        relationship: String,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        cursor: Option<Uuid>,
    },
    Preview {
        record_id: Uuid,
        #[arg(long)]
        relationship_depth: Option<u8>,
        #[arg(long)]
        relationship_limit: Option<u32>,
    },
    ResolvedPreview {
        record_id: Uuid,
        #[arg(long)]
        context_id: Uuid,
    },
    Search {
        #[arg(long)]
        blueprint: String,
        #[arg(long)]
        version: Option<i64>,
        #[arg(long, default_value = "")]
        query: String,
        #[arg(long, default_value_t = DEFAULT_LIST_LIMIT)]
        size: u32,
        #[arg(long)]
        cursor: Option<String>,
        /// JSON array; return records containing every requested system tag.
        #[arg(long)]
        system_tags: Option<String>,
        /// JSON array of structured search filters, or a file containing it.
        #[arg(long)]
        filters: Option<String>,
        #[arg(long)]
        outdated: bool,
        #[arg(long)]
        include_total: bool,
        /// JSON array of relationship-tree facet requests, or a file containing it.
        #[arg(long)]
        relationship_tree_facets: Option<String>,
        /// JSON array of `{field, selected_target_ids}` filters on targets
        /// reached through one to three relationship hops, or a file containing it.
        #[arg(long)]
        relationship_filters: Option<String>,
        /// Only records with --export-status at this export extension's
        /// destination.
        #[arg(long, requires = "export_status")]
        export_extension_id: Option<String>,
        /// The extension's connection; its default destination when omitted.
        #[arg(long, requires = "export_extension_id")]
        export_connection: Option<String>,
        #[arg(long, value_enum, requires = "export_extension_id")]
        export_status: Option<ExportState>,
        /// Only records with open findings, only acknowledged ones, or none
        /// unresolved. Needs `rules.read`.
        #[arg(long, value_enum)]
        data_quality: Option<DataQuality>,
        /// Context whose values filters, sorting and table values resolve;
        /// `default` when omitted.
        #[arg(long)]
        context_code: Option<String>,
        /// Leave the blueprint out of the response, for later pages.
        #[arg(long)]
        omit_blueprint: bool,
        /// Leave each item's preview and related records out of the response.
        #[arg(long)]
        omit_previews: bool,
        #[arg(long)]
        sort_field: Option<String>,
        #[arg(long, value_enum, requires = "sort_field", default_value_t = SortDirection::Asc)]
        sort_direction: SortDirection,
        /// The publication channel's context code; required to sort by
        /// publication status.
        #[arg(long, requires = "sort_field")]
        sort_context_code: Option<String>,
    },
    Form {
        record_id: Uuid,
    },
    Update {
        record_id: Uuid,
        #[arg(long)]
        values: Option<PathBuf>,
        #[arg(long)]
        relationships: Option<PathBuf>,
        #[arg(long)]
        remove_values: Option<PathBuf>,
        #[arg(long)]
        context_id: Option<Uuid>,
        /// JSON array of agent/operator-owned tags. Omit to retain existing tags.
        #[arg(long)]
        system_tags: Option<String>,
        /// JSON object of agent/operator-owned metadata. Omit to retain existing metadata.
        #[arg(long)]
        system_metadata: Option<String>,
        /// Fail instead of overwriting when the record changed after this
        /// `updated_at` (RFC 3339).
        #[arg(long)]
        expected_updated_at: Option<String>,
    },
    Migrate {
        record_id: Uuid,
        /// JSON array or file of scalar migration values.
        #[arg(long)]
        values: Option<String>,
        /// JSON array or file of relationship migration sets.
        #[arg(long)]
        relationships: Option<String>,
        /// JSON array or file of attribute codes to discard.
        #[arg(long)]
        discard_attributes: Option<String>,
        /// Fail instead of overwriting when the record changed after this
        /// `updated_at` (RFC 3339).
        #[arg(long)]
        expected_updated_at: Option<String>,
    },
    Hierarchy {
        record_id: Uuid,
        #[arg(long)]
        context_id: Uuid,
        #[arg(long)]
        field: String,
    },
    IncomingRelationships {
        record_id: Uuid,
        #[arg(long)]
        relationships: String,
        #[arg(long)]
        size: Option<u32>,
        #[arg(long)]
        cursor: Option<String>,
    },
    /// List the system tags on a blueprint's records, most used first.
    SystemTags {
        #[arg(long)]
        blueprint: String,
        #[arg(long)]
        version: Option<i64>,
        /// Only tags starting with this text, ignoring case.
        #[arg(long)]
        prefix: Option<String>,
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        limit: Option<u32>,
    },
    FacetChildren {
        #[arg(long)]
        blueprint: String,
        #[arg(long)]
        version: Option<i64>,
        #[arg(long)]
        query: Option<String>,
        #[arg(long)]
        source_relationship_field: Option<String>,
        #[arg(long)]
        hierarchy_field: Option<String>,
        #[arg(long)]
        context_id: Uuid,
        #[arg(long)]
        parent_id: Option<Uuid>,
        #[arg(long)]
        cursor: Option<Uuid>,
        #[arg(long)]
        selected_target_ids: Option<String>,
        /// JSON array of this level's node IDs to return even outside the page.
        #[arg(long)]
        include_ids: Option<String>,
    },
    Publication {
        #[command(subcommand)]
        command: RecordPublicationCommand,
    },
    Changes {
        record_id: Uuid,
        #[command(flatten)]
        page: PageArgs,
    },
    ValueHistory {
        record_id: Uuid,
        #[command(flatten)]
        page: PageArgs,
    },
    /// The movements that changed a record's balances, such as a stock
    /// item's receipts and issues, in the order they changed them.
    Movements {
        record_id: Uuid,
        /// Continue after a page: its `next_cursor`.
        #[arg(long)]
        cursor: Option<String>,
        /// Movements per page (1-500, default 100).
        #[arg(long)]
        limit: Option<i64>,
    },
    RestoreValue {
        record_id: Uuid,
        history_id: Uuid,
        /// Fail instead of overwriting when the record changed after this
        /// `updated_at` (RFC 3339).
        #[arg(long)]
        expected_updated_at: Option<String>,
    },
    /// Copy a record, with its values, as a new record. Records that are
    /// part of it (its `owned_records`), such as an order's lines, are
    /// copied too; `owned_records` counts them per blueprint.
    Duplicate {
        record_id: Uuid,
        /// Only report what a duplicate would copy along with the record,
        /// and the unique values it must be given (`required_values`).
        #[arg(long, conflicts_with = "values")]
        preview: bool,
        /// JSON array or file of default-context values for the unique key
        /// attributes the copy leaves out, shaped as in `record create`.
        #[arg(long)]
        values: Option<String>,
    },
    /// Display labels of several records; ones you cannot read are left out.
    Labels {
        /// Record ID; repeat for several (at most 100).
        #[arg(long = "record-id", required = true)]
        record_ids: Vec<Uuid>,
    },
    /// List the status transitions of a record and whether each is allowed.
    Transitions {
        record_id: Uuid,
        #[arg(long)]
        context_id: Option<Uuid>,
    },
    /// Move a status attribute to another status option.
    Transition {
        record_id: Uuid,
        /// Status attribute code.
        #[arg(long)]
        attribute: String,
        /// Target status option code.
        #[arg(long)]
        to: String,
        #[arg(long)]
        context_id: Option<Uuid>,
        /// Fail instead of overwriting when the record changed after this
        /// `updated_at` (RFC 3339).
        #[arg(long)]
        expected_updated_at: Option<String>,
    },
    /// Move a locked status out of its final state (requires `records.unlock`).
    Unlock {
        record_id: Uuid,
        /// Status attribute code.
        #[arg(long)]
        attribute: String,
        /// Target status option code.
        #[arg(long)]
        to: String,
        #[arg(long)]
        context_id: Option<Uuid>,
        /// The record's current `updated_at` (RFC 3339).
        #[arg(long)]
        expected_updated_at: String,
    },
    /// List a record's approval decisions, newest first.
    Approvals {
        record_id: Uuid,
        #[command(flatten)]
        before: CursorArgs,
    },
    /// List the retention holds on a record's files, newest first.
    RetentionHolds {
        record_id: Uuid,
        #[command(flatten)]
        before: CursorArgs,
    },
    /// Read and write a record's comments.
    Comment {
        #[command(subcommand)]
        command: CommentCommand,
    },
    /// The record's data quality rules, findings and runs.
    Rule {
        #[command(subcommand)]
        command: RecordRuleCommand,
    },
    /// Show where connector exports sent a record and their state.
    ExportStatus {
        record_id: Uuid,
    },
    MigrateBulk {
        #[arg(long)]
        blueprint: String,
        #[arg(long)]
        from_version: i64,
        #[arg(long, default_value_t = MIGRATE_BULK_PAGE_SIZE)]
        size: u32,
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum RecordPublicationCommand {
    List {
        record_id: Uuid,
    },
    Publish {
        record_id: Uuid,
        #[arg(long)]
        context_id: Uuid,
    },
    Unpublish {
        record_id: Uuid,
        #[arg(long)]
        context_id: Uuid,
    },
    PublishAll {
        record_id: Uuid,
    },
    /// Check whether a record can be published to each channel.
    Readiness {
        record_id: Uuid,
    },
    /// Publication states of several records.
    Status {
        /// Record ID; repeat for several (at most 100).
        #[arg(long = "record-id", required = true)]
        record_ids: Vec<Uuid>,
    },
}

pub(crate) async fn record_command(api: &Api, command: RecordCommand) -> Result<String, CliError> {
    match command {
        RecordCommand::Create {
            blueprint,
            version,
            values,
            context_id,
            files,
            system_tags,
            system_metadata,
        } => {
            let values = match values {
                Some(values) => values_body_from_file(&values, context_id)?["values"].take(),
                None => json!([]),
            };
            let mut body = json!({
                "blueprint": { "code": blueprint, "version": version },
                "values": values,
                "files": json_array_argument(files.as_deref(), "--files")?,
            });
            add_system_fields(&mut body, system_tags, system_metadata)?;
            api.post_json("/records", body).await
        }
        RecordCommand::Get { record_id, include } => match include {
            Some(include) => {
                api.get(&format!(
                    "/records/{}?include={include}",
                    segment(record_id)
                ))
                .await
            }
            // The API answers with the record's form; without `--include`
            // the command prints the record alone.
            None => api
                .get_value(&format!("/records/{}", segment(record_id)))
                .await
                .map(|mut form| form[RECORD_FIELD].take().to_string()),
        },
        RecordCommand::Delete { record_id } => {
            api.delete(&format!("/records/{}", segment(record_id)))
                .await
        }
        RecordCommand::Batch { operations } => {
            api.post_json(
                "/records/batch",
                json!({ "operations": json_array_input(&operations, "--operations")? }),
            )
            .await
        }
        RecordCommand::List {
            blueprint,
            related_from,
            relationship,
            limit,
            cursor,
        } => {
            api.get(&with_query(
                "/records",
                [
                    ("blueprint", Some(blueprint)),
                    ("related_from", Some(related_from.to_string())),
                    ("relationship", Some(relationship)),
                    ("limit", limit.map(|limit| limit.to_string())),
                    ("cursor", cursor.map(|cursor| cursor.to_string())),
                ],
            ))
            .await
        }
        RecordCommand::Preview {
            record_id,
            relationship_depth,
            relationship_limit,
        } => {
            api.get(&with_query(
                &format!("/records/{}/preview", segment(record_id)),
                [
                    (
                        "relationship_depth",
                        relationship_depth.map(|depth| depth.to_string()),
                    ),
                    (
                        "relationship_limit",
                        relationship_limit.map(|limit| limit.to_string()),
                    ),
                ],
            ))
            .await
        }
        RecordCommand::ResolvedPreview {
            record_id,
            context_id,
        } => {
            api.get(&with_query(
                &format!("/records/{}/resolved-preview", segment(record_id)),
                [("context_id", Some(context_id.to_string()))],
            ))
            .await
        }
        RecordCommand::Search {
            blueprint,
            version,
            query,
            size,
            cursor,
            system_tags,
            filters,
            outdated,
            include_total,
            relationship_tree_facets,
            relationship_filters,
            export_extension_id,
            export_connection,
            export_status,
            data_quality,
            context_code,
            omit_blueprint,
            omit_previews,
            sort_field,
            sort_direction,
            sort_context_code,
        } => {
            let mut body = json!({
                "blueprint": { "code": blueprint, "version": version },
                "query": query,
                "filters": json_array_argument(filters.as_deref(), "--filters")?,
                "relationship_filters": json_array_argument(
                    relationship_filters.as_deref(),
                    "--relationship-filters",
                )?,
                "data_quality": data_quality.map(DataQuality::as_str),
                "outdated": outdated,
                "context_code": context_code,
                "include_total": include_total,
                "include_blueprint": !omit_blueprint,
                "include_previews": !omit_previews,
                "relationship_tree_facets": json_array_argument(
                    relationship_tree_facets.as_deref(),
                    "--relationship-tree-facets",
                )?,
                "page": { "size": size, "cursor": cursor },
            });
            if let (Some(extension_id), Some(status)) = (export_extension_id, export_status) {
                body["export_status"] = json!({
                    "extension_id": extension_id,
                    "connection": export_connection,
                    "status": status.as_str(),
                });
            }
            if let Some(field) = sort_field {
                body["sort"] = json!({
                    "field": field,
                    "direction": sort_direction.as_str(),
                    "context_code": sort_context_code,
                });
            }
            if let Some(tags) = system_tags {
                body["system_tags"] = json_string_array_input(&tags, "--system-tags")?;
            }
            api.post_json("/records/search", body).await
        }
        RecordCommand::Form { record_id } => {
            api.get(&format!("/records/{}", segment(record_id))).await
        }
        RecordCommand::Update {
            record_id,
            values,
            relationships,
            remove_values,
            context_id,
            system_tags,
            system_metadata,
            expected_updated_at,
        } => {
            let mut body = form_update_body(
                values.as_ref(),
                relationships.as_ref(),
                remove_values.as_ref(),
                context_id,
            )?;
            add_system_fields(&mut body, system_tags, system_metadata)?;
            body["expected_updated_at"] = json!(expected_updated_at);
            api.put_json(&format!("/records/{}", segment(record_id)), body)
                .await
        }
        RecordCommand::Hierarchy {
            record_id,
            context_id,
            field,
        } => {
            api.get(&with_query(
                &format!("/records/{}/hierarchy", segment(record_id)),
                [
                    ("context_id", Some(context_id.to_string())),
                    ("field", Some(field)),
                ],
            ))
            .await
        }
        RecordCommand::IncomingRelationships {
            record_id,
            relationships,
            size,
            cursor,
        } => {
            api.post_json(
                &format!("/records/{}/incoming-relationships", segment(record_id)),
                json!({
                    "relationships": json_array_input(&relationships, "--relationships")?,
                    "page": { "size": size, "cursor": cursor },
                }),
            )
            .await
        }
        RecordCommand::SystemTags {
            blueprint,
            version,
            prefix,
            limit,
        } => {
            api.post_json(
                "/records/facets/system-tags",
                json!({
                    "blueprint": { "code": blueprint, "version": version },
                    "prefix": prefix,
                    "limit": limit,
                }),
            )
            .await
        }
        RecordCommand::FacetChildren {
            blueprint,
            version,
            query,
            source_relationship_field,
            hierarchy_field,
            context_id,
            parent_id,
            cursor,
            selected_target_ids,
            include_ids,
        } => {
            api.post_json(
                "/records/facets/relationship-tree/children",
                json!({
                    "blueprint": { "code": blueprint, "version": version },
                    "query": query,
                    "source_relationship_field": source_relationship_field,
                    "hierarchy_field": hierarchy_field,
                    "context_id": context_id,
                    "parent_id": parent_id,
                    "cursor": cursor,
                    "selected_target_ids": json_array_argument(
                        selected_target_ids.as_deref(),
                        "--selected-target-ids",
                    )?,
                    "include_ids": json_array_argument(include_ids.as_deref(), "--include-ids")?,
                }),
            )
            .await
        }
        RecordCommand::Publication { command } => record_publication_command(api, command).await,
        RecordCommand::Changes { record_id, page } => {
            api.get(&with_query(
                &format!("/records/{}/changes", segment(record_id)),
                page.query(),
            ))
            .await
        }
        RecordCommand::ValueHistory { record_id, page } => {
            api.get(&with_query(
                &format!("/records/{}/values/history", segment(record_id)),
                page.query(),
            ))
            .await
        }
        RecordCommand::Movements {
            record_id,
            cursor,
            limit,
        } => {
            api.get(&with_query(
                &format!("/records/{}/movements", segment(record_id)),
                [
                    ("cursor", cursor),
                    ("limit", limit.map(|limit| limit.to_string())),
                ],
            ))
            .await
        }
        RecordCommand::RestoreValue {
            record_id,
            history_id,
            expected_updated_at,
        } => {
            api.post(&with_query(
                &format!(
                    "/records/{}/values/history/{}/restore",
                    segment(record_id),
                    segment(history_id)
                ),
                [("expected_updated_at", expected_updated_at)],
            ))
            .await
        }
        RecordCommand::Duplicate {
            record_id,
            preview,
            values,
        } => {
            let path = format!("/records/{}/duplicate", segment(record_id));
            if preview {
                api.get(&format!("{path}/preview")).await
            } else {
                api.post_json(
                    &path,
                    json!({ "values": json_array_argument(values.as_deref(), "--values")? }),
                )
                .await
            }
        }
        RecordCommand::Labels { record_ids } => {
            api.post_json("/records/labels", json!({ "record_ids": record_ids }))
                .await
        }
        RecordCommand::Transitions {
            record_id,
            context_id,
        } => {
            api.get(&with_query(
                &format!("/records/{}/status-transitions", segment(record_id)),
                [("context_id", context_id.map(|id| id.to_string()))],
            ))
            .await
        }
        RecordCommand::Transition {
            record_id,
            attribute,
            to,
            context_id,
            expected_updated_at,
        } => {
            let body = json!({
                "expected_updated_at": expected_updated_at,
                "values": [{
                    "kind": "scalar",
                    "attribute_code": attribute,
                    "context_id": context_id,
                    "value": to,
                }],
            });
            api.put_json(&format!("/records/{}", segment(record_id)), body)
                .await
        }
        RecordCommand::Unlock {
            record_id,
            attribute,
            to,
            context_id,
            expected_updated_at,
        } => {
            let body = json!({
                "attribute_code": attribute,
                "context_id": context_id,
                "to": to,
                "expected_updated_at": expected_updated_at,
            });
            api.post_json(
                &format!("/records/{}/status-unlock", segment(record_id)),
                body,
            )
            .await
        }
        RecordCommand::Approvals { record_id, before } => {
            api.get(&with_query(
                &format!("/records/{}/approvals", segment(record_id)),
                before.query(),
            ))
            .await
        }
        RecordCommand::RetentionHolds { record_id, before } => {
            api.get(&with_query(
                &format!("/records/{}/retention-holds", segment(record_id)),
                before.query(),
            ))
            .await
        }
        RecordCommand::Comment { command } => comment_command(api, command).await,
        RecordCommand::Rule { command } => record_rule_command(api, command).await,
        RecordCommand::ExportStatus { record_id } => {
            api.get(&format!("/records/{}/export-status", segment(record_id)))
                .await
        }
        RecordCommand::Migrate {
            record_id,
            values,
            relationships,
            discard_attributes,
            expected_updated_at,
        } => {
            let remediation = MigrationRemediation {
                values: values.as_deref(),
                relationships: relationships.as_deref(),
                discard_attributes: discard_attributes.as_deref(),
                expected_updated_at: expected_updated_at.as_deref(),
            };
            let result = migrate_record(api, record_id, false, remediation).await?;
            Ok(result.to_string())
        }
        RecordCommand::MigrateBulk {
            blueprint,
            from_version,
            size,
            dry_run,
        } => migrate_records(api, &blueprint, from_version, size, dry_run).await,
    }
}

/// Sets the agent/operator-owned tags and metadata a write was given.
fn add_system_fields(
    body: &mut Value,
    system_tags: Option<String>,
    system_metadata: Option<String>,
) -> Result<(), CliError> {
    if let Some(tags) = system_tags {
        body["system_tags"] = json_string_array_input(&tags, "--system-tags")?;
    }
    if let Some(metadata) = system_metadata {
        body["system_metadata"] = json_object_input(&metadata, "--system-metadata")?;
    }
    Ok(())
}

pub(crate) async fn record_publication_command(
    api: &Api,
    command: RecordPublicationCommand,
) -> Result<String, CliError> {
    match command {
        RecordPublicationCommand::List { record_id } => {
            api.get(&format!("/records/{}/publications", segment(record_id)))
                .await
        }
        RecordPublicationCommand::Publish {
            record_id,
            context_id,
        } => {
            api.post_json(
                &format!("/records/{}/publications", segment(record_id)),
                json!({"context_id":context_id}),
            )
            .await
        }
        RecordPublicationCommand::Unpublish {
            record_id,
            context_id,
        } => {
            api.post_json(
                &format!("/records/{}/publications/unpublish", segment(record_id)),
                json!({"context_id":context_id}),
            )
            .await
        }
        RecordPublicationCommand::PublishAll { record_id } => {
            api.post(&format!(
                "/records/{}/publications/publish-all",
                segment(record_id)
            ))
            .await
        }
        RecordPublicationCommand::Readiness { record_id } => {
            api.get(&format!(
                "/records/{}/publications/readiness",
                segment(record_id)
            ))
            .await
        }
        RecordPublicationCommand::Status { record_ids } => {
            api.post_json("/records/publications", json!({ "record_ids": record_ids }))
                .await
        }
    }
}

/// Caller-supplied input for a record migration that needs it.
#[derive(Clone, Copy, Default)]
pub(crate) struct MigrationRemediation<'a> {
    /// JSON array or file of scalar migration values.
    pub(crate) values: Option<&'a str>,
    /// JSON array or file of relationship migration sets.
    pub(crate) relationships: Option<&'a str>,
    /// JSON array or file of attribute codes to discard.
    pub(crate) discard_attributes: Option<&'a str>,
    /// Fail when the record changed after this `updated_at`.
    pub(crate) expected_updated_at: Option<&'a str>,
}

impl MigrationRemediation<'_> {
    fn is_empty(&self) -> bool {
        self.values.is_none() && self.relationships.is_none() && self.discard_attributes.is_none()
    }
}

pub(crate) async fn migrate_record(
    api: &Api,
    record_id: Uuid,
    dry_run: bool,
    remediation: MigrationRemediation<'_>,
) -> Result<Value, CliError> {
    let preview = api
        .send_value(
            Method::POST,
            &format!(
                "/records/{}/blueprint-migration/preview",
                segment(record_id)
            ),
            None,
        )
        .await?;
    let status = preview["status"]
        .as_str()
        .ok_or(CliError::InvalidResponse)?;
    // Bulk migration supplies no remediation input, so a needs-input preview is
    // a classification result, not a migration request. Manual migration may
    // submit the caller's explicit remediation arrays.
    if status == MIGRATION_BLOCKED
        || dry_run
        || (status == MIGRATION_NEEDS_INPUT && remediation.is_empty())
    {
        return Ok(json!({
            "record_id": record_id,
            "status": status,
            "issues": preview["issues"],
        }));
    }
    let migration_id = preview["migration_id"]
        .as_str()
        .ok_or(CliError::InvalidResponse)?;
    let target_version = preview["target"]["blueprint"]["version"]
        .as_i64()
        .ok_or(CliError::InvalidResponse)?;
    let body = json!({
        "migration_id": migration_id,
        "expected_target_version": target_version,
        "values": json_array_argument(remediation.values, "--values")?,
        "relationships": json_array_argument(remediation.relationships, "--relationships")?,
        "discard_attributes": json_array_argument(
            remediation.discard_attributes,
            "--discard-attributes",
        )?,
    });
    let path = with_query(
        &format!("/records/{}/blueprint-migration", segment(record_id)),
        [(
            "expected_updated_at",
            remediation.expected_updated_at.map(str::to_owned),
        )],
    );
    api.send_value(Method::POST, &path, Some(body)).await
}

pub(crate) async fn migrate_records(
    api: &Api,
    blueprint: &str,
    from_version: i64,
    size: u32,
    dry_run: bool,
) -> Result<String, CliError> {
    if from_version <= 0 {
        return Err(CliError::Input(
            "--from-version must be positive".to_owned(),
        ));
    }
    if size == 0 {
        return Err(CliError::Input("--size must be positive".to_owned()));
    }
    let mut cursor: Option<String> = None;
    let mut seen_cursors = std::collections::HashSet::new();
    let mut migrated = 0;
    let mut ready = 0;
    let mut needs_input = Vec::new();
    let mut blocked = Vec::new();
    let mut failed = Vec::new();
    loop {
        if let Some(current_cursor) = cursor.as_ref()
            && !seen_cursors.insert(current_cursor.clone())
        {
            return Err(CliError::InvalidResponse);
        }
        let page = api
            .send_value(
                Method::POST,
                "/records/search",
                Some(json!({
                    "blueprint": { "code": blueprint, "version": from_version },
                    "query": "",
                    "filters": [],
                    "page": { "size": size, "cursor": cursor },
                })),
            )
            .await?;
        let items = page["items"].as_array().ok_or(CliError::InvalidResponse)?;
        for item in items {
            let record_id = item["id"]
                .as_str()
                .ok_or(CliError::InvalidResponse)?
                .parse::<Uuid>()
                .map_err(|_| CliError::InvalidResponse)?;
            match migrate_record(api, record_id, dry_run, MigrationRemediation::default()).await {
                Ok(result) => match result["status"].as_str() {
                    Some(MIGRATION_READY) => ready += 1,
                    Some(MIGRATION_NEEDS_INPUT) => needs_input.push(result),
                    Some(MIGRATION_BLOCKED) => blocked.push(result),
                    _ => migrated += 1,
                },
                Err(error) => failed.push(json!({
                    "record_id": record_id,
                    "error": error.json()["error"],
                })),
            }
        }
        cursor = match page.get("next_cursor") {
            Some(Value::Null) => None,
            Some(Value::String(cursor)) if !cursor.is_empty() => Some(cursor.clone()),
            _ => return Err(CliError::InvalidResponse),
        };
        if cursor.is_none() {
            break;
        }
    }
    // A dry run only classifies records, so skipped ones are its normal answer.
    let incomplete =
        !failed.is_empty() || (!dry_run && !(needs_input.is_empty() && blocked.is_empty()));
    let summary = serde_json::to_string(&json!({
        "blueprint": blueprint,
        "from_version": from_version,
        "dry_run": dry_run,
        "migrated": migrated,
        "ready": ready,
        "needs_input": needs_input,
        "blocked": blocked,
        "failed": failed,
    }))
    .map_err(|_| CliError::InvalidResponse)?;
    if incomplete {
        return Err(CliError::Incomplete { summary });
    }
    Ok(summary)
}
