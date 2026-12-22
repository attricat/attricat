use super::openapi::{CREATED, JsonResponse};
use crate::http::openapi::Created;
use crate::repository::{
    SolutionPackApplication, SolutionPackApplicationSummary, SolutionPackCheckRun,
    SolutionPackCheckRunSummary,
};
use axum::{
    body::to_bytes,
    extract::{FromRequest, Multipart, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{
    AppState,
    auth::ScopedRepository,
    error::ApiError,
    extractors::{ApiBytes, ApiPath, ApiQuery, ZSTD_MEDIA_TYPE, media_type},
    lists::{OffsetQuery, Page, full_offset_page},
};
use crate::{
    repository::{CreateSolutionPackPlanRequest, SolutionPackPlan, SolutionPackPlanSource},
    solution_pack_extensions::{
        SolutionPackExtensionError, install_planned_extensions, resolve_official_extensions,
    },
    solution_pack_sample_data::SAMPLE_AUTOMATION_WARNING,
    solution_pack_seeds::{
        ContextMappingRequest, MAX_SOLUTION_PACK_CONTEXTS, seed_inspection_summary,
    },
    solution_packs::{
        BlueprintMappingRequest, BlueprintPublication, MAX_SOLUTION_PACK_ARCHIVE_BYTES,
        MAX_SOLUTION_PACK_BLUEPRINTS, MAX_SOLUTION_PACK_CHECK_RUN_RESPONSE_BYTES,
        MAX_SOLUTION_PACK_INSPECTION_RESPONSE_BYTES, MAX_SOLUTION_PACK_PLAN_RESPONSE_BYTES,
        MAX_SOLUTION_PACK_PRESENTATION_ASSETS, PresentationAssetMappingRequest,
        SolutionPackExtensionRequirement, SolutionPackResource, ValidatedSolutionPack,
    },
};

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct InspectionResponse {
    archive_sha256: String,
    manifest: ManifestSummary,
    resources: ResourceSummaries,
    extensions: Vec<ExtensionRequirementSummary>,
    guidance: GuidanceInspectionSummary,
    sample_data: Option<SampleDataInspectionSummary>,
    /// Prerequisite seeds, contexts, rules, workflows, and saved searches.
    seeds: serde_json::Value,
    warnings: Vec<&'static str>,
}

#[derive(Serialize, schemars::JsonSchema)]
struct SampleDataInspectionSummary {
    key: String,
    classification: &'static str,
    record_count: usize,
    scalar_fact_count: usize,
    relationship_fact_count: usize,
    file_count: usize,
    canonical_sha256: String,
}

#[derive(Serialize, schemars::JsonSchema)]
struct ManifestSummary {
    manifest_version: u32,
    id: String,
    name: String,
    version: String,
    description: String,
    attricat: AttricatSummary,
}

#[derive(Serialize, schemars::JsonSchema)]
struct AttricatSummary {
    host_api: String,
}

#[derive(Serialize, schemars::JsonSchema)]
struct ResourceSummaries {
    blueprints: Vec<BlueprintSummary>,
    workspace_settings: Vec<WorkspaceSettingSummary>,
    presentation_assets: Vec<PresentationAssetSummary>,
}

#[derive(Serialize, schemars::JsonSchema)]
struct PresentationAssetSummary {
    key: String,
    purpose: String,
    media_type: String,
    required: bool,
    source_sha256: String,
    stored_sha256: String,
    source_byte_size: usize,
    stored_byte_size: usize,
    width: Option<u32>,
    height: Option<u32>,
}

#[derive(Serialize, schemars::JsonSchema)]
struct BlueprintSummary {
    key: String,
    code: String,
    required: bool,
    sha256: String,
    includes: Vec<BlueprintIncludeSummary>,
}

#[derive(Serialize, schemars::JsonSchema)]
struct BlueprintIncludeSummary {
    alias: String,
    key: String,
}

#[derive(Serialize, schemars::JsonSchema)]
struct WorkspaceSettingSummary {
    key: String,
    required: bool,
    sha256: String,
    kind: String,
    entry_count: usize,
}

#[derive(Serialize, schemars::JsonSchema)]
struct ExtensionRequirementSummary {
    key: String,
    id: String,
    version: String,
    required: bool,
    configuration_template: Option<ConfigurationTemplateSummary>,
}

#[derive(Serialize, schemars::JsonSchema)]
struct ConfigurationTemplateSummary {
    path: String,
    sha256: String,
}

#[derive(Serialize, schemars::JsonSchema)]
struct GuidanceInspectionSummary {
    readme_bytes: Option<usize>,
    release_notes_bytes: Option<usize>,
    setup_checklist_items: usize,
    checks: Vec<CheckInspectionSummary>,
}

#[derive(Serialize, schemars::JsonSchema)]
struct CheckInspectionSummary {
    key: String,
    title: String,
    predicate_type: String,
}

/// Decompresses and validates a solution-pack archive off the async executor.
async fn unpack_solution_pack(
    archive: impl Into<Bytes>,
) -> Result<ValidatedSolutionPack, ApiError> {
    let archive = archive.into();
    super::run_blocking(move || ValidatedSolutionPack::from_tar_zst(&archive))
        .await
        .map_err(|error| ApiError::invalid_input(error.to_string()))
}

/// Validates and summarizes an uploaded solution-pack archive without storing
/// the archive or applying any resources to the workspace.
pub(super) async fn inspect(
    ScopedRepository(_repository): ScopedRepository,
    headers: HeaderMap,
    ApiBytes(archive): ApiBytes,
) -> Result<JsonResponse<InspectionResponse>, ApiError> {
    require_zstd(&headers)?;

    let pack = unpack_solution_pack(archive).await?;
    let manifest = pack.manifest();
    let blueprints = manifest
        .resources
        .blueprints
        .iter()
        .map(|resource| blueprint_summary(&pack, resource))
        .collect();
    let response = InspectionResponse {
        archive_sha256: pack.archive_sha256().to_owned(),
        manifest: ManifestSummary {
            manifest_version: manifest.manifest_version,
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            version: manifest.version.clone(),
            description: manifest.description.clone(),
            attricat: AttricatSummary {
                host_api: manifest.attricat.host_api.clone(),
            },
        },
        resources: ResourceSummaries {
            blueprints,
            presentation_assets: manifest
                .resources
                .presentation_assets
                .iter()
                .map(|resource| {
                    let asset = pack
                        .presentation_asset(&resource.key)
                        .expect("validated presentation asset is available");
                    PresentationAssetSummary {
                        key: resource.key.clone(),
                        purpose: resource.purpose.clone(),
                        media_type: resource.media_type.clone(),
                        required: resource.required,
                        source_sha256: asset.source_sha256.clone(),
                        stored_sha256: asset.stored_sha256.clone(),
                        source_byte_size: asset.source_byte_size,
                        stored_byte_size: asset.stored_bytes.len(),
                        width: asset.width,
                        height: asset.height,
                    }
                })
                .collect(),
            workspace_settings: manifest
                .resources
                .workspace_settings
                .iter()
                .map(|resource| {
                    let (kind, entry_count) = if resource.key == "workspace/explore-navigation" {
                        (
                            "explore_navigation",
                            pack.explore_navigation()
                                .expect("validated workspace setting is available")
                                .entries
                                .len(),
                        )
                    } else if resource.key == "workspace/lexicon" {
                        (
                            "lexicon",
                            pack.lexicon()
                                .expect("validated workspace setting is available")
                                .len(),
                        )
                    } else {
                        (
                            "extension_layout",
                            pack.extension_layout()
                                .expect("validated workspace setting is available")
                                .entries
                                .len(),
                        )
                    };
                    WorkspaceSettingSummary {
                        key: resource.key.clone(),
                        required: resource.required,
                        sha256: resource.sha256.clone(),
                        kind: kind.to_owned(),
                        entry_count,
                    }
                })
                .collect(),
        },
        extensions: manifest
            .extensions
            .iter()
            .map(extension_requirement_summary)
            .collect(),
        guidance: GuidanceInspectionSummary {
            readme_bytes: pack.guidance().readme_markdown.as_ref().map(String::len),
            release_notes_bytes: pack
                .guidance()
                .release_notes_markdown
                .as_ref()
                .map(String::len),
            setup_checklist_items: pack
                .guidance()
                .setup_checklist
                .as_ref()
                .map_or(0, |checklist| checklist.items.len()),
            checks: pack
                .checks()
                .iter()
                .map(|check| CheckInspectionSummary {
                    key: check.key.clone(),
                    title: check.title.clone(),
                    predicate_type: check.predicate.predicate_type().to_owned(),
                })
                .collect(),
        },
        sample_data: pack
            .sample_data()
            .map(|sample| SampleDataInspectionSummary {
                key: "sample-data/default".to_owned(),
                classification: "synthetic",
                record_count: sample.declaration.records.len(),
                scalar_fact_count: sample.scalar_fact_count,
                relationship_fact_count: sample.relationship_fact_count,
                file_count: sample.files.len(),
                canonical_sha256: sample.canonical_sha256.clone(),
            }),
        seeds: seed_inspection_summary(&pack),
        warnings: pack
            .sample_data()
            .map(|_| vec![SAMPLE_AUTOMATION_WARNING])
            .unwrap_or_default(),
    };
    inspection_json(&response)
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CreatePlanQuery {
    prefix: String,
    blueprint_publication: BlueprintPublication,
    #[serde(default)]
    include_sample_data: bool,
}

/// Validates an uploaded archive again and persists an immutable dry-run. Raw
/// zstd remains the no-choice protocol; multipart adds only explicit blueprint
/// selections and still streams the archive into a bounded buffer.
pub(super) async fn create_plan(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiQuery(query): ApiQuery<CreatePlanQuery>,
    request: Request,
) -> Result<Created<SolutionPackPlan>, ApiError> {
    let (archive, mappings, asset_mappings, context_mappings) = parse_plan_request(request).await?;
    let pack = unpack_solution_pack(archive).await?;
    let official_extensions = resolve_official_extensions(
        &repository,
        state.official_extension_releases.as_ref(),
        &pack,
    )
    .await
    .map_err(extension_error)?;
    let plan = repository
        .create_solution_pack_plan(
            &pack,
            CreateSolutionPackPlanRequest {
                prefix: &query.prefix,
                publication: query.blueprint_publication,
                blueprint_mappings: &mappings,
                asset_mappings: &asset_mappings,
                context_mappings: &context_mappings,
                include_sample_data: query.include_sample_data,
                official_extensions: &official_extensions,
                source: SolutionPackPlanSource::LocalArchive,
            },
            state.object_store.as_ref(),
        )
        .await?;
    Ok(Created(plan))
}

async fn parse_plan_request(
    request: Request,
) -> Result<
    (
        Bytes,
        Vec<BlueprintMappingRequest>,
        Vec<PresentationAssetMappingRequest>,
        Vec<ContextMappingRequest>,
    ),
    ApiError,
> {
    let media_type = media_type(request.headers());
    if media_type.is_some_and(|value| value.eq_ignore_ascii_case(ZSTD_MEDIA_TYPE)) {
        let bytes = to_bytes(request.into_body(), MAX_SOLUTION_PACK_ARCHIVE_BYTES)
            .await
            .map_err(|_| ApiError::payload_too_large())?;
        return Ok((bytes, Vec::new(), Vec::new(), Vec::new()));
    }
    if !media_type.is_some_and(|value| value.eq_ignore_ascii_case("multipart/form-data")) {
        return Err(ApiError::unsupported_media_type());
    }

    let mut multipart = Multipart::from_request(request, &())
        .await
        .map_err(|error| {
            if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
                ApiError::payload_too_large()
            } else {
                ApiError::invalid_input("invalid solution-pack multipart request".into())
            }
        })?;
    let mut archive = None;
    let mut mappings = Vec::new();
    let mut asset_mappings = Vec::new();
    let mut context_mappings = Vec::new();
    let mut metadata_bytes = 0usize;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|error| multipart_error(error, "invalid solution-pack multipart request"))?
    {
        match field.name() {
            Some("archive") => {
                if archive.is_some() {
                    return Err(ApiError::invalid_input(
                        "multipart request contains duplicate archive parts".into(),
                    ));
                }
                if field.content_type() != Some(ZSTD_MEDIA_TYPE) {
                    return Err(ApiError::unsupported_media_type());
                }
                let mut bytes = Vec::new();
                while let Some(chunk) = field
                    .chunk()
                    .await
                    .map_err(|error| multipart_error(error, "invalid solution-pack archive part"))?
                {
                    if bytes.len().saturating_add(chunk.len()) > MAX_SOLUTION_PACK_ARCHIVE_BYTES {
                        return Err(ApiError::payload_too_large());
                    }
                    bytes.extend_from_slice(&chunk);
                }
                archive = Some(Bytes::from(bytes));
            }
            Some("asset_map") => {
                read_mapping_part(
                    &mut field,
                    &mut metadata_bytes,
                    &mut asset_mappings,
                    MappingPart {
                        label: "presentation asset mapping",
                        shape: "{key,id}",
                        max_parts: MAX_SOLUTION_PACK_PRESENTATION_ASSETS,
                    },
                )
                .await?;
            }
            Some("context_map") => {
                read_mapping_part(
                    &mut field,
                    &mut metadata_bytes,
                    &mut context_mappings,
                    MappingPart {
                        label: "context mapping",
                        shape: "{key,code}",
                        max_parts: MAX_SOLUTION_PACK_CONTEXTS,
                    },
                )
                .await?;
            }
            Some("blueprint_map") => {
                read_mapping_part(
                    &mut field,
                    &mut metadata_bytes,
                    &mut mappings,
                    MappingPart {
                        label: "blueprint mapping",
                        shape: "{key,code}",
                        max_parts: MAX_SOLUTION_PACK_BLUEPRINTS,
                    },
                )
                .await?;
            }
            _ => {
                return Err(ApiError::invalid_input(
                    "unknown solution-pack multipart part".into(),
                ));
            }
        }
    }
    let archive = archive.ok_or_else(|| {
        ApiError::invalid_input("multipart request is missing the archive part".into())
    })?;
    Ok((archive, mappings, asset_mappings, context_mappings))
}

/// Combined size bound of every mapping part in one plan request.
const MAX_MAPPING_METADATA_BYTES: usize = 64 * 1024;

/// One kind of JSON mapping part in a plan request.
struct MappingPart {
    label: &'static str,
    shape: &'static str,
    max_parts: usize,
}

/// Reads one JSON mapping part into `mappings`, keeping all mapping parts of
/// the request within [`MAX_MAPPING_METADATA_BYTES`].
async fn read_mapping_part<T: serde::de::DeserializeOwned>(
    field: &mut axum::extract::multipart::Field<'_>,
    metadata_bytes: &mut usize,
    mappings: &mut Vec<T>,
    part: MappingPart,
) -> Result<(), ApiError> {
    let MappingPart {
        label,
        shape,
        max_parts,
    } = part;
    if mappings.len() >= max_parts {
        return Err(ApiError::invalid_input(format!("too many {label}s")));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = field
        .chunk()
        .await
        .map_err(|error| multipart_error(error, format!("invalid {label} part")))?
    {
        if metadata_bytes
            .saturating_add(bytes.len())
            .saturating_add(chunk.len())
            > MAX_MAPPING_METADATA_BYTES
        {
            return Err(ApiError::invalid_input(
                "mapping metadata exceeds the size limit".into(),
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    *metadata_bytes += bytes.len();
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| ApiError::invalid_input(format!("{label} must be UTF-8")))?;
    mappings.push(
        serde_json::from_str(text).map_err(|_| {
            ApiError::invalid_input(format!("{label} must be a {shape} JSON object"))
        })?,
    );
    Ok(())
}

fn multipart_error(
    error: axum::extract::multipart::MultipartError,
    message: impl Into<String>,
) -> ApiError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ApiError::payload_too_large()
    } else {
        ApiError::invalid_input(message.into())
    }
}

pub(super) async fn apply_plan(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(plan_id): ApiPath<Uuid>,
) -> Result<JsonResponse<SolutionPackApplication>, ApiError> {
    // Demo visitors share the workspace and cannot undo what a pack adds.
    super::demo::refuse_in_demo_workspace(&state, repository.workspace_id()).await?;
    // Extensions come first: reviewed steps may reference their contributions.
    install_planned_extensions(
        &repository,
        state.object_store.clone(),
        state.official_extension_releases.as_ref(),
        plan_id,
    )
    .await
    .map_err(extension_error)?;
    let application = repository
        .apply_solution_pack_plan(plan_id, state.object_store.as_ref())
        .await?;
    application_json(&application)
}

pub(super) fn extension_error(error: SolutionPackExtensionError) -> ApiError {
    match error {
        SolutionPackExtensionError::RegistryUnavailable => {
            ApiError::service_unavailable("the official extension registry is unavailable")
        }
        SolutionPackExtensionError::InvalidRelease { .. }
        | SolutionPackExtensionError::UnmetDependency { .. }
        | SolutionPackExtensionError::DependencyCycle => ApiError::invalid_input(error.to_string()),
        SolutionPackExtensionError::ReleaseChanged(_) => {
            crate::repository::RepositoryError::SolutionPackPlanStale.into()
        }
        SolutionPackExtensionError::Install(error) => super::extensions::install_error(error),
        SolutionPackExtensionError::Repository(error) => error.into(),
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ListApplicationsQuery {
    /// How many items to return.
    limit: Option<i64>,
    /// The `next_cursor` of the previous page.
    cursor: Option<String>,
}

const DEFAULT_HISTORY_PAGE_SIZE: i64 = 25;
const MAX_HISTORY_PAGE_SIZE: i64 = 100;

impl ListApplicationsQuery {
    pub(super) fn bounds(&self) -> Result<(i64, i64), ApiError> {
        OffsetQuery::new(self.limit, self.cursor.clone())
            .bounds_within(DEFAULT_HISTORY_PAGE_SIZE, MAX_HISTORY_PAGE_SIZE)
    }
}

pub(super) async fn list_applications(
    ScopedRepository(repository): ScopedRepository,
    ApiQuery(query): ApiQuery<ListApplicationsQuery>,
) -> Result<JsonResponse<Page<SolutionPackApplicationSummary>>, ApiError> {
    let (limit, offset) = query.bounds()?;
    let applications = repository
        .list_solution_pack_applications(limit, offset)
        .await?;
    application_json(&full_offset_page(applications, (limit, offset)))
}

pub(super) async fn get_application(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(application_id): ApiPath<Uuid>,
) -> Result<JsonResponse<SolutionPackApplication>, ApiError> {
    let application = repository
        .get_solution_pack_application(application_id)
        .await?
        .ok_or_else(|| ApiError::not_found("solution-pack application"))?;
    application_json(&application)
}

pub(super) async fn abandon_application(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(application_id): ApiPath<Uuid>,
    ApiBytes(body): ApiBytes,
) -> Result<JsonResponse<SolutionPackApplication>, ApiError> {
    require_empty_body(&body, "solution-pack abandonment")?;
    let application = repository
        .abandon_solution_pack_application(application_id)
        .await?;
    application_json(&application)
}

pub(super) async fn rerun_checks(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(application_id): ApiPath<Uuid>,
    ApiBytes(body): ApiBytes,
) -> Result<JsonResponse<SolutionPackCheckRun, CREATED>, ApiError> {
    require_empty_body(&body, "solution-pack check rerun")?;
    let run = repository
        .rerun_solution_pack_checks(application_id)
        .await?;
    Ok(check_json(&run)?.with_status())
}

pub(super) async fn list_check_runs(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(application_id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<ListApplicationsQuery>,
) -> Result<JsonResponse<Page<SolutionPackCheckRunSummary>>, ApiError> {
    let (limit, offset) = query.bounds()?;
    let runs = repository
        .list_solution_pack_check_runs(application_id, limit, offset)
        .await?;
    check_json(&full_offset_page(runs, (limit, offset)))
}

pub(super) async fn get_check_run(
    ScopedRepository(repository): ScopedRepository,
    ApiPath((application_id, run_id)): ApiPath<(Uuid, Uuid)>,
) -> Result<JsonResponse<SolutionPackCheckRun>, ApiError> {
    let run = repository
        .get_solution_pack_check_run(application_id, run_id)
        .await?
        .ok_or_else(|| ApiError::not_found("solution-pack check run"))?;
    check_json(&run)
}

pub(super) async fn get_plan(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(plan_id): ApiPath<Uuid>,
) -> Result<JsonResponse<SolutionPackPlan>, ApiError> {
    let plan = repository
        .get_solution_pack_plan(plan_id)
        .await?
        .ok_or_else(|| ApiError::not_found("solution-pack plan"))?;
    plan_json(&plan)
}

fn require_zstd(headers: &HeaderMap) -> Result<(), ApiError> {
    if !media_type(headers).is_some_and(|value| value.eq_ignore_ascii_case(ZSTD_MEDIA_TYPE)) {
        return Err(ApiError::unsupported_media_type());
    }
    Ok(())
}

/// The inspection summary is derived from the uploaded archive, so an
/// oversized one is the client's input problem.
fn inspection_json(
    response: &InspectionResponse,
) -> Result<JsonResponse<InspectionResponse>, ApiError> {
    bounded_json(
        response,
        MAX_SOLUTION_PACK_INSPECTION_RESPONSE_BYTES,
        ApiError::invalid_input(
            "solution-pack inspection summary exceeds the size limit".to_owned(),
        ),
    )
}

// The remaining guards cover server-stored state (possibly after a committed
// mutation), so exceeding them is a server fault rather than a client error.
fn application_json<T: Serialize>(response: &T) -> Result<JsonResponse<T>, ApiError> {
    bounded_json(
        response,
        MAX_SOLUTION_PACK_PLAN_RESPONSE_BYTES,
        ApiError::internal("solution-pack application summary exceeds the size limit"),
    )
}

fn check_json<T: Serialize>(response: &T) -> Result<JsonResponse<T>, ApiError> {
    bounded_json(
        response,
        MAX_SOLUTION_PACK_CHECK_RUN_RESPONSE_BYTES,
        ApiError::internal("solution-pack check response exceeds the size limit"),
    )
}

fn plan_json(response: &SolutionPackPlan) -> Result<JsonResponse<SolutionPackPlan>, ApiError> {
    bounded_json(
        response,
        MAX_SOLUTION_PACK_PLAN_RESPONSE_BYTES,
        ApiError::internal("solution-pack plan summary exceeds the size limit"),
    )
}

/// Encodes `response` once, refusing it when the JSON exceeds `limit`.
fn bounded_json<T: Serialize>(
    response: &T,
    limit: usize,
    exceeded: ApiError,
) -> Result<JsonResponse<T>, ApiError> {
    let response_bytes = serde_json::to_vec(response)
        .map_err(|_| ApiError::internal("solution-pack response could not be encoded"))?;
    if response_bytes.len() > limit {
        return Err(exceeded);
    }
    Ok(JsonResponse::new(
        ([(header::CONTENT_TYPE, "application/json")], response_bytes).into_response(),
    ))
}

/// Commands that take no input still reject a body, so a client cannot
/// believe it sent options that were ignored.
pub(super) fn require_empty_body(body: &Bytes, command: &str) -> Result<(), ApiError> {
    if body.is_empty() {
        Ok(())
    } else {
        Err(ApiError::invalid_input(format!(
            "{command} body must be empty"
        )))
    }
}

fn blueprint_summary(
    pack: &ValidatedSolutionPack,
    resource: &SolutionPackResource,
) -> BlueprintSummary {
    let blueprint = pack
        .blueprint(&resource.key)
        .expect("validated blueprint resource is available");
    BlueprintSummary {
        key: resource.key.clone(),
        code: blueprint.code().to_owned(),
        required: resource.required,
        sha256: resource.sha256.clone(),
        includes: blueprint
            .includes()
            .iter()
            .map(|include| BlueprintIncludeSummary {
                alias: include.alias().to_owned(),
                key: include.key().to_owned(),
            })
            .collect(),
    }
}

fn extension_requirement_summary(
    requirement: &SolutionPackExtensionRequirement,
) -> ExtensionRequirementSummary {
    ExtensionRequirementSummary {
        key: requirement.key.clone(),
        id: requirement.id.clone(),
        version: requirement.version.clone(),
        required: requirement.required,
        configuration_template: requirement.configuration_template.as_ref().map(|template| {
            ConfigurationTemplateSummary {
                path: template.path.clone(),
                sha256: template.sha256.clone(),
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repository::{SolutionPackCheckRun, SolutionPackCheckRunSummary};

    fn response_with_description(description: String) -> InspectionResponse {
        InspectionResponse {
            archive_sha256: "0".repeat(64),
            manifest: ManifestSummary {
                manifest_version: 1,
                id: "attricat.test".to_owned(),
                name: "Test".to_owned(),
                version: "1.0.0".to_owned(),
                description,
                attricat: AttricatSummary {
                    host_api: "^1.0".to_owned(),
                },
            },
            resources: ResourceSummaries {
                blueprints: Vec::new(),
                workspace_settings: Vec::new(),
                presentation_assets: Vec::new(),
            },
            extensions: Vec::new(),
            guidance: GuidanceInspectionSummary {
                readme_bytes: None,
                release_notes_bytes: None,
                setup_checklist_items: 0,
                checks: Vec::new(),
            },
            sample_data: None,
            seeds: serde_json::json!({}),
            warnings: Vec::new(),
        }
    }

    #[test]
    fn inspection_response_size_guard_rejects_oversized_json() {
        assert!(inspection_json(&response_with_description("small".into())).is_ok());
        assert!(
            inspection_json(&response_with_description(
                "x".repeat(MAX_SOLUTION_PACK_INSPECTION_RESPONSE_BYTES)
            ))
            .is_err()
        );
    }

    #[test]
    fn check_response_guard_accepts_maximum_bounded_result_evidence() {
        let now = chrono::Utc::now();
        let results = (0..64)
            .map(|position| crate::repository::SolutionPackCheckResult {
                position,
                key: format!("checks/check_{position}"),
                title: "x".repeat(200),
                predicate_type: "extension_installed".to_owned(),
                passed: true,
                reason_code: "installed".to_owned(),
                summary: "Check passed.".to_owned(),
                evidence: serde_json::json!({"bounded":"x".repeat(3900)}),
                evaluated_at: now,
            })
            .collect();
        let run = SolutionPackCheckRun {
            summary: SolutionPackCheckRunSummary {
                id: Uuid::nil(),
                application_id: Uuid::nil(),
                request_id: Uuid::nil(),
                correlation_id: Uuid::nil(),
                trigger: "manual".to_owned(),
                total_count: 64,
                passed_count: 64,
                failed_count: 0,
                started_at: now,
                completed_at: now,
            },
            results,
        };
        assert!(serde_json::to_vec(&run).unwrap().len() > 256 * 1024);
        assert!(check_json(&run).is_ok());
    }
}
