//! Writes an export's archive, part by part.
//!
//! The archive grows in memory until it holds [`WorkspaceExportLimits`]'s
//! part size; then that part is uploaded and, in one transaction fenced by
//! the task's lease, its entity tag, the entries it finished and the writer's
//! [`Progress`] are saved. A worker that stops for any reason loses at most
//! the bytes after the last saved part, and the next one rebuilds them from
//! the saved cursor. Nothing larger than one part plus one page of records or
//! one chunk of a file is ever held in memory.

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use attricat_domain::states::WorkspaceExportStatus;
use attricat_storage::{
    MAX_MULTIPART_PARTS, MIN_MULTIPART_PART_BYTES, ObjectStore, ObjectStoreError,
};
use bytes::Bytes;
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use super::{
    WORKSPACE_EXPORT_FORMAT, WORKSPACE_EXPORT_FORMAT_VERSION, WORKSPACE_EXPORT_MEDIA_TYPE,
    sections::{
        RECORD_TABLES, Section, WORKSPACE_TABLES, blueprint_definition_path, compression_for,
        context_codes, csv_path, records_path,
    },
    zip_writer::{
        EntryCompression, FinishedEntry, MAX_CLASSIC_ENTRY_BYTES, ZipCheckpoint, ZipStreamWriter,
    },
};
use crate::repository::{AttricatRepository, RepositoryError, stored_code};
use attricat_domain::model::CsvSeparator;

/// The archive's own description of its format.
const README: &str = include_str!("README.md");
/// Lines one query reads for a JSON Lines table.
const TABLE_PAGE_ROWS: i64 = 1000;
/// Records one query reads; their values are loaded together.
const RECORD_PAGE_ROWS: i64 = 500;
/// Records per CSV file, so each stays within what an import accepts.
pub const CSV_FILE_RECORDS: i64 = 5000;
/// Blueprint definitions or files one query reads.
const OBJECT_PAGE_ROWS: i64 = 100;
/// The most of a stored file written between two checks for a full part.
const FILE_SLICE_BYTES: usize = 1 << 20;
/// Central directory entries one query reads.
const DIRECTORY_PAGE_ROWS: i64 = 1000;
/// A records file longer than this continues in the next one, so no text
/// entry needs ZIP64 sizes.
const RECORDS_FILE_SPLIT_BYTES: u64 = 1 << 30;
/// A rough size of one record in the archive, to size parts before writing.
const ESTIMATED_RECORD_BYTES: i64 = 8 * 1024;
/// Parts are sized so the estimate fills at most this many; the rest of S3's
/// limit absorbs a wrong estimate, and parts grow if that runs out too.
const PLANNED_PARTS: i64 = 5_000;
/// Parts are whole mebibytes.
const PART_ROUNDING: i64 = 1 << 20;
/// The largest part S3 accepts.
const MAX_PART_BYTES: usize = 5 * 1024 * 1024 * 1024;
/// Files listed by ID in the manifest when their content could not be read.
const MAX_LISTED_MISSING_FILES: usize = 1000;
/// The default part size: large enough that 10,000 parts hold 160 GiB.
const DEFAULT_PART_BYTES: usize = 16 * 1024 * 1024;
/// How long one task run writes before it hands the worker back.
const DEFAULT_RUN_SLICE: Duration = Duration::from_secs(5 * 60);

/// Sizes one run works with. Tests shrink them.
#[derive(Clone, Copy, Debug)]
pub struct WorkspaceExportLimits {
    /// The smallest part uploaded before the last one.
    pub part_bytes: usize,
    /// How long one run writes before it returns [`WorkspaceExportRun::Paused`].
    pub run_slice: Duration,
    /// How long the finished archive is kept.
    pub retention: TimeDelta,
}

impl Default for WorkspaceExportLimits {
    fn default() -> Self {
        Self {
            part_bytes: DEFAULT_PART_BYTES,
            run_slice: DEFAULT_RUN_SLICE,
            retention: TimeDelta::days(i64::from(super::DEFAULT_WORKSPACE_EXPORT_RETENTION_DAYS)),
        }
    }
}

impl WorkspaceExportLimits {
    /// The default sizes, keeping archives for `days`.
    pub fn with_retention_days(days: u32) -> Self {
        Self {
            retention: TimeDelta::days(i64::from(days)),
            ..Self::default()
        }
    }
}

/// What one run did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkspaceExportRun {
    /// The archive is ready to download.
    Completed,
    /// The run's time ran out after a saved part; the next run continues.
    Paused,
    /// The export had already finished or failed.
    Settled,
}

/// The writer's saved position.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Progress {
    zip: ZipCheckpoint,
    plan: Vec<Section>,
    section: usize,
    cursor: Cursor,
    next_part: u32,
    /// The part size; it doubles if the upload nears S3's part limit.
    part_bytes: usize,
    records_done: i64,
    files_done: i64,
    counts: BTreeMap<String, u64>,
    /// Record files by blueprint code.
    record_files: BTreeMap<String, Vec<String>>,
    /// CSV files by blueprint code.
    csv_files: BTreeMap<String, Vec<String>>,
    /// Blueprints whose records cannot be written as CSV.
    csv_skipped: Vec<String>,
    missing_files: Vec<Value>,
    missing_file_count: u64,
    /// When the workspace was suspended at the start, if it was.
    suspended_at: Option<DateTime<Utc>>,
    /// The last part is uploaded; only completing the upload remains.
    written: bool,
}

/// Where the current section stands.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Cursor {
    /// The last row written, in the section's own terms.
    key: Option<String>,
    /// Which file of a section that writes several is open, from 1.
    part: u32,
    /// How far into the open stored file.
    offset: Option<u64>,
}

#[derive(sqlx::FromRow)]
struct ExportRow {
    status: String,
    object_key: String,
    upload_id: Option<String>,
    progress: Value,
    created_at: DateTime<Utc>,
}

/// A saved central directory entry.
#[derive(sqlx::FromRow)]
struct EntryRow {
    position: i32,
    name: String,
    crc32: i64,
    compressed_size: i64,
    uncompressed_size: i64,
    header_offset: i64,
    zip64: bool,
}

/// Whether a run goes on.
enum Flow {
    Continue,
    Pause,
}

struct Run<'a> {
    store: &'a dyn ObjectStore,
    export_id: Uuid,
    object_key: String,
    upload_id: String,
    progress: Progress,
    writer: ZipStreamWriter,
    deadline: Instant,
    created_at: DateTime<Utc>,
}

impl AttricatRepository {
    /// Writes the export's archive until it is finished or `limits.run_slice`
    /// has passed after a saved part.
    pub async fn run_workspace_export_task(
        &self,
        store: &dyn ObjectStore,
        export_id: Uuid,
        limits: WorkspaceExportLimits,
    ) -> Result<WorkspaceExportRun, RepositoryError> {
        let row = sqlx::query_as::<_, ExportRow>(
            "SELECT status, object_key, upload_id, progress, created_at FROM workspace_exports WHERE workspace_id = $1 AND id = $2",
        )
        .bind(self.workspace_id.0)
        .bind(export_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(RepositoryError::NotFound("workspace export"))?;
        let status: WorkspaceExportStatus = stored_code(row.status)?;
        let (upload_id, progress) = match (status, row.upload_id) {
            (WorkspaceExportStatus::Running, Some(upload_id)) => (
                upload_id,
                serde_json::from_value::<Progress>(row.progress)
                    .map_err(|error| RepositoryError::WorkspaceExportWriter(error.to_string()))?,
            ),
            (WorkspaceExportStatus::Queued | WorkspaceExportStatus::Running, _) => {
                self.begin_export(store, export_id, &row.object_key, limits)
                    .await?
            }
            _ => return Ok(WorkspaceExportRun::Settled),
        };
        let mut run = Run {
            store,
            export_id,
            object_key: row.object_key,
            upload_id,
            writer: ZipStreamWriter::resume(progress.zip.clone(), row.created_at),
            progress,
            deadline: Instant::now() + limits.run_slice,
            created_at: row.created_at,
        };
        if !run.progress.written {
            loop {
                if run.progress.section >= run.progress.plan.len() {
                    break;
                }
                if let Flow::Pause = self.step(&mut run).await? {
                    return Ok(WorkspaceExportRun::Paused);
                }
            }
            self.save_part(&mut run, true).await?;
        }
        self.complete_export(&run, limits).await?;
        Ok(WorkspaceExportRun::Completed)
    }

    /// Plans the archive, starts its upload and marks the export running.
    async fn begin_export(
        &self,
        store: &dyn ObjectStore,
        export_id: Uuid,
        object_key: &str,
        limits: WorkspaceExportLimits,
    ) -> Result<(String, Progress), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let mut connection = self.pool.acquire().await?;
        let families = Self::export_families(&mut connection, workspace_id).await?;
        let totals = Self::export_totals(&mut connection, workspace_id).await?;
        let suspended_at: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT suspended_at FROM workspaces WHERE id = $1")
                .bind(workspace_id)
                .fetch_one(&mut *connection)
                .await?;
        drop(connection);
        let mut plan = vec![Section::Readme];
        plan.extend(WORKSPACE_TABLES.map(|table| Section::Table { table }));
        plan.push(Section::BlueprintDefinitions);
        plan.extend(families.iter().map(|family| Section::Records {
            blueprint_id: family.id,
            code: family.code.clone(),
        }));
        plan.extend(RECORD_TABLES.map(|table| Section::Table { table }));
        plan.push(Section::ValueHistory);
        plan.extend(families.iter().map(|family| Section::Csv {
            blueprint_id: family.id,
            code: family.code.clone(),
        }));
        plan.extend([
            Section::FileIndex,
            Section::Files,
            Section::Manifest,
            Section::CentralDirectory,
        ]);
        // Files and records appear about twice (records as JSON and CSV),
        // plus history; the estimate keeps a margin for that.
        let estimate = 2 * (totals.file_bytes + totals.records * ESTIMATED_RECORD_BYTES);
        let planned =
            (estimate / PLANNED_PARTS + PART_ROUNDING - 1) / PART_ROUNDING * PART_ROUNDING;
        let part_bytes = limits.part_bytes.max(planned as usize).min(MAX_PART_BYTES);
        let progress = Progress {
            plan,
            next_part: 1,
            part_bytes,
            suspended_at,
            ..Progress::default()
        };
        let upload_id = store
            .start_multipart(object_key, WORKSPACE_EXPORT_MEDIA_TYPE)
            .await
            .map_err(storage_error)?;
        let saved = async {
            let mut transaction = self.pool.begin().await?;
            sqlx::query("UPDATE workspace_exports SET status = $3, upload_id = $4, part_bytes = $5, records_total = $6, files_total = $7, progress = $8, started_at = COALESCE(started_at, now()), updated_at = now() WHERE workspace_id = $1 AND id = $2 AND status IN ('queued', 'running')")
                .bind(workspace_id)
                .bind(export_id)
                .bind(WorkspaceExportStatus::Running.as_str())
                .bind(&upload_id)
                .bind(part_bytes as i64)
                .bind(totals.records)
                .bind(totals.files)
                .bind(serde_json::to_value(&progress).map_err(|error| RepositoryError::WorkspaceExportWriter(error.to_string()))?)
                .execute(&mut *transaction)
                .await?;
            sqlx::query("DELETE FROM workspace_export_parts WHERE workspace_id = $1 AND export_id = $2")
                .bind(workspace_id)
                .bind(export_id)
                .execute(&mut *transaction)
                .await?;
            sqlx::query("DELETE FROM workspace_export_entries WHERE workspace_id = $1 AND export_id = $2")
                .bind(workspace_id)
                .bind(export_id)
                .execute(&mut *transaction)
                .await?;
            self.ensure_task_fence(&mut transaction).await?;
            transaction.commit().await?;
            Ok::<_, RepositoryError>(())
        }
        .await;
        if let Err(error) = saved {
            let _ = store.abort_multipart(object_key, &upload_id).await;
            return Err(error);
        }
        Ok((upload_id, progress))
    }

    /// Writes the next page of the current section.
    async fn step(&self, run: &mut Run<'_>) -> Result<Flow, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let section = run.progress.plan[run.progress.section].clone();
        let mut connection = self.pool.acquire().await?;
        let finished = match section {
            Section::Readme => {
                let readme = README
                    .replace(
                        "{{workspace_name}}",
                        &self.export_workspace_name(&mut connection).await?,
                    )
                    .replace(
                        "{{exported_at}}",
                        &run.created_at.format("%Y-%m-%d %H:%M UTC").to_string(),
                    )
                    .replace("{{export_id}}", &run.export_id.to_string())
                    .replace("{{csv_rows}}", &CSV_FILE_RECORDS.to_string());
                run.writer
                    .write_entry("README.md", EntryCompression::Text, readme.as_bytes());
                true
            }
            Section::Table { table } => {
                if !run.writer.has_open_entry() {
                    run.writer
                        .start_entry(table.path(), EntryCompression::Text, false);
                }
                let rows = table
                    .page(
                        &mut connection,
                        workspace_id,
                        run.progress.cursor.key.as_deref(),
                        TABLE_PAGE_ROWS,
                    )
                    .await?;
                let done = (rows.len() as i64) < TABLE_PAGE_ROWS;
                for (key, line) in rows {
                    write_line(&mut run.writer, &line);
                    run.progress.count(table.count_name());
                    run.progress.cursor.key = Some(key);
                }
                if done {
                    run.writer.finish_entry();
                }
                done
            }
            Section::BlueprintDefinitions => {
                let rows = Self::export_definitions_page(
                    &mut connection,
                    workspace_id,
                    run.progress.cursor.key.as_deref(),
                    OBJECT_PAGE_ROWS,
                )
                .await?;
                let done = (rows.len() as i64) < OBJECT_PAGE_ROWS;
                for (key, code, version, definition) in rows {
                    run.writer.write_entry(
                        &blueprint_definition_path(&code, version),
                        EntryCompression::Text,
                        definition.as_bytes(),
                    );
                    run.progress.cursor.key = Some(key);
                }
                done
            }
            Section::Records { blueprint_id, code } => {
                let part = run.progress.cursor.part.max(1);
                if !run.writer.has_open_entry() {
                    let path = records_path(&code, part);
                    run.writer.start_entry(&path, EntryCompression::Text, false);
                    let files = run.progress.record_files.entry(code.clone()).or_default();
                    if !files.contains(&path) {
                        files.push(path);
                    }
                }
                let after = parse_id(run.progress.cursor.key.as_deref());
                let ids = Self::export_record_ids(
                    &mut connection,
                    workspace_id,
                    blueprint_id,
                    after,
                    RECORD_PAGE_ROWS,
                )
                .await?;
                let done = (ids.len() as i64) < RECORD_PAGE_ROWS;
                let contexts = context_codes(&mut connection, workspace_id).await?;
                let lines = Self::export_record_lines(
                    &mut connection,
                    workspace_id,
                    &code,
                    &ids,
                    &contexts,
                )
                .await?;
                for line in &lines {
                    write_line(&mut run.writer, line);
                }
                run.progress.records_done += lines.len() as i64;
                run.progress.counts_add("records", lines.len() as u64);
                if let Some(last) = ids.last() {
                    run.progress.cursor.key = Some(last.to_string());
                }
                let full = run
                    .writer
                    .open_entry_size()
                    .is_some_and(|size| size >= RECORDS_FILE_SPLIT_BYTES);
                if done || full {
                    run.writer.finish_entry();
                    run.progress.cursor.part = part + 1;
                }
                done
            }
            Section::ValueHistory => {
                if !run.writer.has_open_entry() {
                    run.writer
                        .start_entry("history/values.jsonl", EntryCompression::Text, false);
                }
                let contexts = context_codes(&mut connection, workspace_id).await?;
                let rows = Self::export_history_page(
                    &mut connection,
                    workspace_id,
                    run.progress.cursor.key.as_deref(),
                    &contexts,
                    TABLE_PAGE_ROWS,
                )
                .await?;
                let done = (rows.len() as i64) < TABLE_PAGE_ROWS;
                for (key, line) in rows {
                    write_line(&mut run.writer, &line);
                    run.progress.count("value_history");
                    run.progress.cursor.key = Some(key);
                }
                if done {
                    run.writer.finish_entry();
                }
                done
            }
            Section::Csv { blueprint_id, code } => {
                let after = parse_id(run.progress.cursor.key.as_deref());
                let ids = Self::export_record_ids(
                    &mut connection,
                    workspace_id,
                    blueprint_id,
                    after,
                    CSV_FILE_RECORDS,
                )
                .await?;
                drop(connection);
                let first = after.is_none();
                if ids.is_empty() && !first {
                    true
                } else {
                    match self
                        .export_records_csv_unfiltered(&code, &ids, CsvSeparator::Comma)
                        .await
                    {
                        Ok(csv) => {
                            let part = run.progress.cursor.part.max(1);
                            let path = csv_path(&code, part);
                            run.writer
                                .write_entry(&path, EntryCompression::Text, csv.as_bytes());
                            run.progress
                                .csv_files
                                .entry(code.clone())
                                .or_default()
                                .push(path);
                            run.progress.cursor.part = part + 1;
                            if let Some(last) = ids.last() {
                                run.progress.cursor.key = Some(last.to_string());
                            }
                            (ids.len() as i64) < CSV_FILE_RECORDS
                        }
                        // A blueprint without a published revision has no
                        // import format; its JSON Lines file still holds
                        // the records.
                        Err(RepositoryError::NotFound(_)) => {
                            run.progress.csv_skipped.push(code.clone());
                            true
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
            Section::FileIndex => {
                if !run.writer.has_open_entry() {
                    run.writer
                        .start_entry("files.jsonl", EntryCompression::Text, false);
                }
                let files = Self::export_files_page(
                    &mut connection,
                    workspace_id,
                    parse_id(run.progress.cursor.key.as_deref()),
                    false,
                    TABLE_PAGE_ROWS,
                )
                .await?;
                let done = (files.len() as i64) < TABLE_PAGE_ROWS;
                for file in files {
                    write_line(&mut run.writer, &file.index_line());
                    run.progress.cursor.key = Some(file.id.to_string());
                }
                if done {
                    run.writer.finish_entry();
                }
                done
            }
            Section::Files => {
                let resuming = run.progress.cursor.offset.is_some();
                let files = Self::export_files_page(
                    &mut connection,
                    workspace_id,
                    parse_id(run.progress.cursor.key.as_deref()),
                    resuming,
                    OBJECT_PAGE_ROWS,
                )
                .await?;
                drop(connection);
                let done = (files.len() as i64) < OBJECT_PAGE_ROWS;
                for file in files {
                    if let Flow::Pause = self.write_file(run, &file).await? {
                        return Ok(Flow::Pause);
                    }
                }
                done
            }
            Section::Manifest => {
                let (workspace, suspended_at) = self.export_workspace(&mut connection).await?;
                drop(connection);
                let manifest =
                    run.progress
                        .manifest(run.export_id, run.created_at, workspace, suspended_at);
                let bytes = serde_json::to_vec_pretty(&manifest)
                    .map_err(|error| RepositoryError::WorkspaceExportWriter(error.to_string()))?;
                run.writer
                    .write_entry("manifest.json", EntryCompression::Text, &bytes);
                true
            }
            Section::CentralDirectory => {
                drop(connection);
                run.writer.start_central_directory();
                return self.write_central_directory(run).await;
            }
        };
        if finished {
            run.progress.section += 1;
            run.progress.cursor = Cursor::default();
        }
        self.save_part_if_full(run).await
    }

    /// Streams one stored file into its entry, saving parts as they fill.
    async fn write_file(
        &self,
        run: &mut Run<'_>,
        file: &super::sections::ExportedFile,
    ) -> Result<Flow, RepositoryError> {
        let size = file.byte_size.max(0) as u64;
        let continuing = run.progress.cursor.key.as_deref() == Some(file.id.to_string().as_str())
            && run.progress.cursor.offset.is_some();
        let mut offset = if continuing {
            run.progress.cursor.offset.unwrap_or_default()
        } else {
            0
        };
        if size > 0 && offset < size {
            let range = format!("bytes={offset}-{}", size - 1);
            match run
                .store
                .get_range_stream(&file.original_key, Some(&range))
                .await
            {
                Ok(object) => {
                    if !continuing {
                        run.writer.start_entry(
                            &file.path(),
                            compression_for(&file.mime_type),
                            size > MAX_CLASSIC_ENTRY_BYTES,
                        );
                    }
                    let mut stream = object.stream;
                    'stream: while let Some(chunk) = stream.next().await {
                        let chunk = chunk.map_err(storage_error)?;
                        let room = (size - offset) as usize;
                        // Storage decides how large a chunk is; slices keep
                        // every part near the part size whatever it decides.
                        for slice in chunk[..chunk.len().min(room)].chunks(FILE_SLICE_BYTES) {
                            run.writer.write(slice);
                            offset += slice.len() as u64;
                            run.progress.cursor.key = Some(file.id.to_string());
                            run.progress.cursor.offset = Some(offset);
                            if let Flow::Pause = self.save_part_if_full(run).await? {
                                return Ok(Flow::Pause);
                            }
                        }
                        if offset >= size {
                            break 'stream;
                        }
                    }
                }
                Err(ObjectStoreError::NotFound) if !continuing => {
                    run.progress.missing(file.id, &file.path());
                    run.progress.cursor = Cursor {
                        key: Some(file.id.to_string()),
                        ..Cursor::default()
                    };
                    return Ok(Flow::Continue);
                }
                Err(ObjectStoreError::NotFound) => {}
                Err(error) => return Err(storage_error(error)),
            }
        } else if !continuing {
            run.writer
                .start_entry(&file.path(), compression_for(&file.mime_type), false);
        }
        // Fewer bytes than recorded: the entry ends where the object did.
        if offset < size {
            run.progress.missing(file.id, &file.path());
        }
        run.writer.finish_entry();
        run.progress.files_done += 1;
        run.progress.count("files");
        run.progress.cursor = Cursor {
            key: Some(file.id.to_string()),
            ..Cursor::default()
        };
        Ok(Flow::Continue)
    }

    /// Lists every finished entry and ends the archive.
    async fn write_central_directory(&self, run: &mut Run<'_>) -> Result<Flow, RepositoryError> {
        loop {
            let after = run
                .progress
                .cursor
                .key
                .as_deref()
                .and_then(|key| key.parse::<i32>().ok())
                .unwrap_or(-1);
            let saved = self
                .saved_entries(run.export_id, after, DIRECTORY_PAGE_ROWS)
                .await?;
            let mut entries = saved;
            if entries.is_empty() {
                entries = run
                    .writer
                    .unsaved_entries()
                    .iter()
                    .filter(|entry| entry.position as i32 > after)
                    .cloned()
                    .collect();
                if entries.is_empty() {
                    run.writer.finish_archive();
                    run.progress.section += 1;
                    run.progress.cursor = Cursor::default();
                    return Ok(Flow::Continue);
                }
            }
            for entry in entries {
                run.writer.write_central_header(&entry);
                run.progress.cursor.key = Some(entry.position.to_string());
            }
            if let Flow::Pause = self.save_part_if_full(run).await? {
                return Ok(Flow::Pause);
            }
        }
    }

    async fn saved_entries(
        &self,
        export_id: Uuid,
        after: i32,
        limit: i64,
    ) -> Result<Vec<FinishedEntry>, RepositoryError> {
        let rows = sqlx::query_as::<_, EntryRow>(
            "SELECT position, name, crc32, compressed_size, uncompressed_size, header_offset, zip64 FROM workspace_export_entries WHERE workspace_id = $1 AND export_id = $2 AND position > $3 ORDER BY position LIMIT $4",
        )
        .bind(self.workspace_id.0)
        .bind(export_id)
        .bind(after)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| FinishedEntry {
                position: row.position as u32,
                name: row.name,
                crc32: row.crc32 as u32,
                compressed_size: row.compressed_size as u64,
                uncompressed_size: row.uncompressed_size as u64,
                header_offset: row.header_offset as u64,
                zip64: row.zip64,
            })
            .collect())
    }

    /// Saves a part once enough is written, and asks to pause when the run's
    /// time is up after it.
    async fn save_part_if_full(&self, run: &mut Run<'_>) -> Result<Flow, RepositoryError> {
        if run.writer.pending_len() < run.progress.part_bytes {
            return Ok(Flow::Continue);
        }
        self.save_part(run, false).await?;
        Ok(if Instant::now() >= run.deadline {
            Flow::Pause
        } else {
            Flow::Continue
        })
    }

    /// Uploads what is written as the next part and saves the position after
    /// it. `last` marks the archive's final part.
    async fn save_part(&self, run: &mut Run<'_>, last: bool) -> Result<(), RepositoryError> {
        let (bytes, entries, zip) = run.writer.cut_part();
        if bytes.is_empty() && !last {
            return Ok(());
        }
        let number = run.progress.next_part;
        if number > MAX_MULTIPART_PARTS {
            return Err(RepositoryError::WorkspaceExportWriter(
                "the archive needs more parts than object storage allows".to_owned(),
            ));
        }
        let size = bytes.len() as i64;
        let etag = if bytes.is_empty() {
            None
        } else {
            Some(
                run.store
                    .put_part(&run.object_key, &run.upload_id, number, Bytes::from(bytes))
                    .await
                    .map_err(storage_error)?,
            )
        };
        run.progress.zip = zip;
        if etag.is_some() {
            run.progress.next_part += 1;
        }
        // Parts double as the upload nears S3's limit, so it is never hit.
        if run.progress.next_part > MAX_MULTIPART_PARTS * 9 / 10 {
            run.progress.part_bytes =
                (run.progress.part_bytes * 2).clamp(MIN_MULTIPART_PART_BYTES, MAX_PART_BYTES);
        }
        run.progress.written = last;
        let mut transaction = self.pool.begin().await?;
        if let Some(etag) = etag {
            sqlx::query("INSERT INTO workspace_export_parts (workspace_id, export_id, part_number, etag, byte_size) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (workspace_id, export_id, part_number) DO UPDATE SET etag = EXCLUDED.etag, byte_size = EXCLUDED.byte_size")
                .bind(self.workspace_id.0)
                .bind(run.export_id)
                .bind(number as i32)
                .bind(etag)
                .bind(size)
                .execute(&mut *transaction)
                .await?;
        }
        save_entries(
            &mut transaction,
            self.workspace_id.0,
            run.export_id,
            &entries,
        )
        .await?;
        let updated = sqlx::query("UPDATE workspace_exports SET progress = $3, records_done = $4, files_done = $5, bytes_written = $6, updated_at = now() WHERE workspace_id = $1 AND id = $2 AND status = 'running'")
            .bind(self.workspace_id.0)
            .bind(run.export_id)
            .bind(serde_json::to_value(&run.progress).map_err(|error| RepositoryError::WorkspaceExportWriter(error.to_string()))?)
            .bind(run.progress.records_done)
            .bind(run.progress.files_done)
            .bind(run.progress.zip.offset as i64)
            .execute(&mut *transaction)
            .await?
            .rows_affected();
        if updated == 0 {
            return Err(RepositoryError::NotFound("workspace export"));
        }
        self.ensure_task_fence(&mut transaction).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Joins the uploaded parts and makes the archive downloadable.
    async fn complete_export(
        &self,
        run: &Run<'_>,
        limits: WorkspaceExportLimits,
    ) -> Result<(), RepositoryError> {
        let parts: Vec<(i32, String)> = sqlx::query_as(
            "SELECT part_number, etag FROM workspace_export_parts WHERE workspace_id = $1 AND export_id = $2 ORDER BY part_number",
        )
        .bind(self.workspace_id.0)
        .bind(run.export_id)
        .fetch_all(&self.pool)
        .await?;
        let parts: Vec<(u32, String)> = parts
            .into_iter()
            .map(|(number, etag)| (number as u32, etag))
            .collect();
        if let Err(error) = run
            .store
            .complete_multipart(&run.object_key, &run.upload_id, &parts)
            .await
        {
            // An earlier run completed the upload but not the export: the
            // object is then there and the upload is gone.
            if run
                .store
                .get_range(&run.object_key, Some("bytes=0-0"))
                .await
                .is_err()
            {
                return Err(storage_error(error));
            }
        }
        let mut transaction = self.pool.begin().await?;
        sqlx::query("UPDATE workspace_exports SET status = $3, byte_size = $4, bytes_written = $4, upload_id = NULL, progress = '{}'::jsonb, records_done = $5, files_done = $6, completed_at = now(), expires_at = now() + $7, updated_at = now() WHERE workspace_id = $1 AND id = $2 AND status = 'running'")
            .bind(self.workspace_id.0)
            .bind(run.export_id)
            .bind(WorkspaceExportStatus::Ready.as_str())
            .bind(run.progress.zip.offset as i64)
            .bind(run.progress.records_done)
            .bind(run.progress.files_done)
            .bind(limits.retention)
            .execute(&mut *transaction)
            .await?;
        sqlx::query(
            "DELETE FROM workspace_export_parts WHERE workspace_id = $1 AND export_id = $2",
        )
        .bind(self.workspace_id.0)
        .bind(run.export_id)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "DELETE FROM workspace_export_entries WHERE workspace_id = $1 AND export_id = $2",
        )
        .bind(self.workspace_id.0)
        .bind(run.export_id)
        .execute(&mut *transaction)
        .await?;
        self.ensure_task_fence(&mut transaction).await?;
        transaction.commit().await?;
        Ok(())
    }

    async fn export_workspace_name(
        &self,
        connection: &mut PgConnection,
    ) -> Result<String, RepositoryError> {
        Ok(
            sqlx::query_scalar("SELECT name FROM workspaces WHERE id = $1")
                .bind(self.workspace_id.0)
                .fetch_one(connection)
                .await?,
        )
    }

    /// The workspace as the manifest names it, and when it was suspended.
    async fn export_workspace(
        &self,
        connection: &mut PgConnection,
    ) -> Result<(Value, Option<DateTime<Utc>>), RepositoryError> {
        let (name, login_identifier, suspended_at): (String, String, Option<DateTime<Utc>>) =
            sqlx::query_as(
                "SELECT name, login_identifier, suspended_at FROM workspaces WHERE id = $1",
            )
            .bind(self.workspace_id.0)
            .fetch_one(connection)
            .await?;
        Ok((
            json!({
                "id": self.workspace_id.0,
                "name": name,
                "login_identifier": login_identifier,
                "suspended_at": suspended_at,
            }),
            suspended_at,
        ))
    }
}

async fn save_entries(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    workspace_id: Uuid,
    export_id: Uuid,
    entries: &[FinishedEntry],
) -> Result<(), RepositoryError> {
    if entries.is_empty() {
        return Ok(());
    }
    let positions: Vec<i32> = entries.iter().map(|entry| entry.position as i32).collect();
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    let crcs: Vec<i64> = entries.iter().map(|entry| i64::from(entry.crc32)).collect();
    let compressed: Vec<i64> = entries
        .iter()
        .map(|entry| entry.compressed_size as i64)
        .collect();
    let uncompressed: Vec<i64> = entries
        .iter()
        .map(|entry| entry.uncompressed_size as i64)
        .collect();
    let offsets: Vec<i64> = entries
        .iter()
        .map(|entry| entry.header_offset as i64)
        .collect();
    let zip64: Vec<bool> = entries.iter().map(|entry| entry.zip64).collect();
    sqlx::query("INSERT INTO workspace_export_entries (workspace_id, export_id, position, name, crc32, compressed_size, uncompressed_size, header_offset, zip64) SELECT $1, $2, * FROM UNNEST($3::int[], $4::text[], $5::bigint[], $6::bigint[], $7::bigint[], $8::bigint[], $9::bool[]) ON CONFLICT (workspace_id, export_id, position) DO NOTHING")
        .bind(workspace_id)
        .bind(export_id)
        .bind(positions)
        .bind(names)
        .bind(crcs)
        .bind(compressed)
        .bind(uncompressed)
        .bind(offsets)
        .bind(zip64)
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

impl Progress {
    fn count(&mut self, name: &str) {
        self.counts_add(name, 1);
    }

    fn counts_add(&mut self, name: &str, amount: u64) {
        *self.counts.entry(name.to_owned()).or_default() += amount;
    }

    fn missing(&mut self, id: Uuid, path: &str) {
        self.missing_file_count += 1;
        if self.missing_files.len() < MAX_LISTED_MISSING_FILES {
            self.missing_files.push(json!({ "id": id, "path": path }));
        }
    }

    fn manifest(
        &self,
        export_id: Uuid,
        created_at: DateTime<Utc>,
        workspace: Value,
        suspended_at: Option<DateTime<Utc>>,
    ) -> Value {
        let blueprints: Vec<Value> = self
            .plan
            .iter()
            .filter_map(|section| match section {
                Section::Records { blueprint_id, code } => Some(json!({
                    "id": blueprint_id,
                    "code": code,
                    "records": self.record_files.get(code).cloned().unwrap_or_default(),
                    "csv": self.csv_files.get(code).cloned().unwrap_or_default(),
                })),
                _ => None,
            })
            .collect();
        // Suspended since before the export started, so nobody changed it.
        let unchanged = self.suspended_at.is_some() && self.suspended_at == suspended_at;
        json!({
            "format": WORKSPACE_EXPORT_FORMAT,
            "format_version": WORKSPACE_EXPORT_FORMAT_VERSION,
            "export_id": export_id,
            "requested_at": created_at,
            "written_at": Utc::now(),
            "attricat_version": env!("CARGO_PKG_VERSION"),
            "workspace": workspace,
            "suspended_throughout": unchanged,
            "counts": self.counts,
            "blueprints": blueprints,
            "csv_skipped": self.csv_skipped,
            "missing_file_count": self.missing_file_count,
            "missing_files": self.missing_files,
        })
    }
}

fn write_line(writer: &mut ZipStreamWriter, line: &Value) {
    let mut bytes = serde_json::to_vec(line).expect("JSON values serialize");
    bytes.push(b'\n');
    writer.write(&bytes);
}

fn parse_id(key: Option<&str>) -> Option<Uuid> {
    key.and_then(|key| key.parse().ok())
}

fn storage_error(error: ObjectStoreError) -> RepositoryError {
    RepositoryError::WorkspaceExportStorage(error.to_string())
}
