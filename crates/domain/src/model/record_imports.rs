//! CSV imports into one blueprint's records, and the CSV export that writes
//! the same format.

use super::*;

/// The largest CSV file an import accepts.
pub const MAX_CSV_IMPORT_BYTES: usize = 10 * 1024 * 1024;
/// Data rows one import may hold, not counting the header.
pub const MAX_CSV_IMPORT_ROWS: usize = 50_000;
/// Columns one CSV file may hold.
pub const MAX_CSV_IMPORT_COLUMNS: usize = 200;
/// Records one CSV export writes, so every export imports back.
pub const MAX_CSV_EXPORT_ROWS: usize = MAX_CSV_IMPORT_ROWS;
/// Issues an import keeps; the counts still cover every row.
pub const MAX_RECORD_IMPORT_ISSUES: usize = 1000;
/// Sample values an uploaded file shows per column.
pub const RECORD_IMPORT_SAMPLE_ROWS: usize = 5;
/// The longest file name an import keeps.
pub const MAX_RECORD_IMPORT_FILE_NAME_CHARS: usize = 255;
/// Imports the list of one person's imports returns.
pub const RECORD_IMPORT_LIST_LIMIT: i64 = 20;
/// Separates the several targets of a relationship within one cell.
pub const CSV_MULTI_VALUE_SEPARATOR: char = '\n';
/// Separates an attribute code from a context code in an exported header,
/// as in `title@pl`.
pub const CSV_CONTEXT_SEPARATOR: char = '@';

crate::code_enum! {
    /// Where a CSV import stands. Previews and the import itself run as
    /// background tasks.
    pub enum RecordImportStatus (UnknownRecordImportStatus: "record import status") {
        /// The file is parsed; nothing has been checked yet.
        Uploaded => "uploaded",
        /// Every row is being checked without writing anything.
        Previewing => "previewing",
        /// The preview finished; the import can start.
        Previewed => "previewed",
        Queued => "queued",
        Running => "running",
        Completed => "completed",
        /// The import stopped before every row was processed.
        Failed => "failed",
        Cancelled => "cancelled",
    }
}

impl RecordImportStatus {
    /// Whether the file may still be previewed with a new mapping.
    pub const fn accepts_preview(self) -> bool {
        matches!(self, Self::Uploaded | Self::Previewed)
    }

    /// Whether a task is checking or importing rows.
    pub const fn is_working(self) -> bool {
        matches!(self, Self::Previewing | Self::Queued | Self::Running)
    }

    /// Whether the import ended and no longer keeps its file.
    pub const fn is_finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

crate::code_enum! {
    /// The field separator of a CSV file.
    pub enum CsvSeparator (UnknownCsvSeparator: "CSV separator") {
        Comma => ",",
        Semicolon => ";",
        Tab => "\t",
    }
}

impl CsvSeparator {
    pub const fn byte(self) -> u8 {
        match self {
            Self::Comma => b',',
            Self::Semicolon => b';',
            Self::Tab => b'\t',
        }
    }

    pub const fn char(self) -> char {
        self.byte() as char
    }
}

crate::code_enum! {
    /// How a relationship column names the records it links to.
    pub enum RelationshipMatch (UnknownRelationshipMatch: "relationship match") {
        /// The target's display label in the default context.
        Label => "label",
        /// The target's first unique key that has one attribute.
        Key => "key",
    }
}

crate::code_enum! {
    /// Which phase of an import an issue was found in.
    pub enum RecordImportPhase (UnknownRecordImportPhase: "record import phase") {
        Preview => "preview",
        Import => "import",
    }
}

/// One column of the file written to one attribute in one context.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordImportColumn {
    /// The column's position in the file, from 0.
    pub column: usize,
    pub attribute_code: String,
    /// The context the value is written in; the default context when absent.
    #[serde(default)]
    pub context_code: Option<String>,
    /// For a relationship, how its cells name their targets.
    #[serde(default)]
    pub relationship_match: Option<RelationshipMatch>,
}

/// How a file's columns become record values. Columns left out are ignored.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordImportMapping {
    pub columns: Vec<RecordImportColumn>,
    /// A unique key of the blueprint: a row whose key matches an existing
    /// record updates that record instead of creating another one.
    #[serde(default)]
    pub update_key: Option<String>,
}

/// One problem with one row, and the column it is about when known.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, schemars::JsonSchema)]
pub struct RecordImportIssue {
    /// The row's number as a spreadsheet shows it: the header is row 1.
    pub row: usize,
    /// The column's position in the file, from 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

/// What a finished preview found.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq, schemars::JsonSchema)]
pub struct RecordImportPreview {
    /// Rows that would create a record.
    pub create_count: usize,
    /// Rows that would update the record their key matches.
    pub update_count: usize,
    /// Rows with at least one issue, which the import would skip.
    pub invalid_count: usize,
}

/// A column of an uploaded file.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, schemars::JsonSchema)]
pub struct RecordImportFileColumn {
    pub column: usize,
    pub header: String,
    /// The first non-empty values, for recognizing the column.
    pub samples: Vec<String>,
}

/// A CSV import and its progress.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RecordImport {
    pub id: Uuid,
    pub blueprint_code: String,
    pub file_name: String,
    pub separator: CsvSeparator,
    pub row_count: usize,
    pub status: RecordImportStatus,
    /// The columns of the file, with samples while the file is kept.
    pub columns: Vec<RecordImportFileColumn>,
    /// The mapping of the latest preview, which the import uses.
    pub mapping: Option<RecordImportMapping>,
    /// Suggested from the headers when the file was uploaded.
    pub suggested_mapping: Option<RecordImportMapping>,
    pub preview: Option<RecordImportPreview>,
    /// The phase the progress, counts and issues describe.
    pub phase: Option<RecordImportPhase>,
    pub processed_rows: usize,
    pub created_count: usize,
    pub updated_count: usize,
    pub failed_count: usize,
    /// At most [`MAX_RECORD_IMPORT_ISSUES`], in row order.
    pub issues: Vec<RecordImportIssue>,
    /// Why the import stopped, when it failed as a whole.
    pub failure: Option<RecordImportFailure>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RecordImportFailure {
    pub code: String,
    pub message: String,
}

/// What a mapping into a blueprint may use.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RecordImportOptions {
    pub blueprint_code: String,
    /// The attributes a column can fill, in blueprint order.
    pub attributes: Vec<RecordImportAttributeOption>,
    /// Context codes a column of a contextual attribute may name; the
    /// default context first.
    pub contexts: Vec<String>,
    /// Unique keys that can match rows to the records they update.
    pub unique_keys: Vec<RecordImportKeyOption>,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RecordImportAttributeOption {
    pub code: String,
    /// The author's name, which may hold lexicon references.
    pub name: Option<String>,
    pub value_type: crate::value_type::ValueType,
    /// Whether contexts other than the default have values of their own.
    pub contextual: bool,
    /// How a relationship's targets can be named; empty for other types.
    pub relationship_matches: Vec<RelationshipMatch>,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RecordImportKeyOption {
    pub code: String,
    pub attributes: Vec<String>,
}

/// Starts checking every row with a mapping.
#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreviewRecordImportRequest {
    pub mapping: RecordImportMapping,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip() {
        crate::codes::assert_codes_round_trip(
            RecordImportStatus::ALL,
            RecordImportStatus::as_str,
            RecordImportStatus::parse,
        );
        crate::codes::assert_codes_round_trip(
            CsvSeparator::ALL,
            CsvSeparator::as_str,
            CsvSeparator::parse,
        );
    }
}
