//! CSV imports into a blueprint's records, and the CSV export of a record
//! search in the format imports read.

use crate::http::lists::List;
use crate::http::openapi::FileResponse;
use crate::http::openapi::{Accepted, Created};
use axum::{
    Extension, Json,
    extract::State,
    http::{HeaderValue, header},
    response::IntoResponse,
};
use serde::Deserialize;
use uuid::Uuid;

use super::{
    AppState, RequestTiming,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, ScopedRepository},
    error::ApiError,
    extractors::{ApiBytes, ApiJson, ApiPath, ApiQuery},
};
use crate::model::{
    CsvSeparator, MAX_CSV_EXPORT_ROWS, MAX_RECORD_IMPORT_FILE_NAME_CHARS,
    PreviewRecordImportRequest, RecordImport, RecordImportOptions, SearchPage,
    SearchRecordsRequest,
};
use crate::repository::RepositoryError;

/// The media type of an export.
const CSV_CONTENT_TYPE: &str = "text/csv; charset=utf-8";

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct UploadQuery {
    blueprint: String,
    file_name: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RecordImportListQuery")]
pub(super) struct ListQuery {
    #[serde(default)]
    blueprint: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RecordExportQuery")]
pub(super) struct ExportQuery {
    #[serde(default)]
    separator: Option<CsvSeparator>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct OptionsQuery {
    blueprint: String,
}

/// The attributes, contexts and keys a mapping into a blueprint may use.
pub(super) async fn options(
    ScopedRepository(repository): ScopedRepository,
    ApiQuery(query): ApiQuery<OptionsQuery>,
) -> Result<Json<RecordImportOptions>, ApiError> {
    Ok(Json(
        repository.record_import_options(&query.blueprint).await?,
    ))
}

/// Keeps an uploaded CSV file (the request body) with the mapping its
/// headers suggest.
pub(super) async fn upload(
    principal: AuthenticatedPrincipal,
    ScopedRepository(repository): ScopedRepository,
    ApiQuery(query): ApiQuery<UploadQuery>,
    ApiBytes(body): ApiBytes,
) -> Result<Created<RecordImport>, ApiError> {
    let length = query.file_name.trim().chars().count();
    if length == 0 || length > MAX_RECORD_IMPORT_FILE_NAME_CHARS {
        return Err(ApiError::text_length(
            "file_name",
            1,
            MAX_RECORD_IMPORT_FILE_NAME_CHARS,
        ));
    }
    let import = repository
        .create_record_import(principal.actor(), &query.blueprint, &query.file_name, &body)
        .await?;
    Ok(Created(import))
}

pub(super) async fn list(
    principal: AuthenticatedPrincipal,
    ScopedRepository(repository): ScopedRepository,
    ApiQuery(query): ApiQuery<ListQuery>,
) -> Result<List<crate::model::RecordImport>, ApiError> {
    let items = repository
        .list_record_imports(principal.0, query.blueprint.as_deref())
        .await?;
    Ok(List(items))
}

pub(super) async fn get(
    principal: AuthenticatedPrincipal,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(import_id): ApiPath<Uuid>,
) -> Result<Json<RecordImport>, ApiError> {
    Ok(Json(
        repository.record_import(principal.0, import_id).await?,
    ))
}

pub(super) async fn preview(
    principal: AuthenticatedPrincipal,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(import_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<PreviewRecordImportRequest>,
) -> Result<Accepted<RecordImport>, ApiError> {
    let import = repository
        .preview_record_import(principal.0, import_id, input.mapping)
        .await?;
    Ok(Accepted(import))
}

pub(super) async fn start(
    principal: AuthenticatedPrincipal,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(import_id): ApiPath<Uuid>,
) -> Result<Accepted<RecordImport>, ApiError> {
    let import = repository
        .start_record_import(principal.0, import_id)
        .await?;
    Ok(Accepted(import))
}

pub(super) async fn cancel(
    principal: AuthenticatedPrincipal,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(import_id): ApiPath<Uuid>,
) -> Result<Json<RecordImport>, ApiError> {
    Ok(Json(
        repository
            .cancel_record_import(principal.0, import_id)
            .await?,
    ))
}

/// Every record a search finds, as CSV in search order.
pub(super) async fn export(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    Extension(timing): Extension<RequestTiming>,
    ApiQuery(query): ApiQuery<ExportQuery>,
    ApiJson(input): ApiJson<SearchRecordsRequest>,
) -> Result<FileResponse, ApiError> {
    let blueprint = input.blueprint.code.clone();
    let mut ids = Vec::new();
    let mut cursor = None;
    loop {
        let page = SearchRecordsRequest {
            include_total: false,
            include_blueprint: false,
            include_previews: false,
            page: SearchPage {
                size: Some(state.max_record_page_size),
                cursor: cursor.take(),
            },
            ..input.clone()
        };
        let response = super::record_reads::search_records(
            &state,
            repository.clone(),
            principal,
            workspace,
            &timing,
            page,
        )
        .await?;
        ids.extend(response.items.iter().map(|item| item.id));
        if ids.len() > MAX_CSV_EXPORT_ROWS {
            return Err(RepositoryError::CsvExportTooLarge {
                max: MAX_CSV_EXPORT_ROWS,
            }
            .into());
        }
        match response.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    let csv = repository
        .export_records_csv(
            principal.actor(),
            &blueprint,
            &ids,
            query.separator.unwrap_or(CsvSeparator::Comma),
        )
        .await?;
    let disposition = format!("attachment; filename=\"{blueprint}.csv\"");
    let mut response = csv.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(CSV_CONTENT_TYPE),
    );
    if let Ok(value) = HeaderValue::from_str(&disposition) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(FileResponse(response))
}
