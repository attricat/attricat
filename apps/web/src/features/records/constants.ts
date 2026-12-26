import type { ExtensionRecordTabKey } from '../extensions/recordTabs';
import { checkViolationErrorCodes } from '../../api/checkViolations';
import type { ApiErrorCode } from '../../api/errors';

/** Largest integer the API accepts for component protocol versions (Rust u32). */
export const MAX_COMPONENT_PROTOCOL_VERSION = 4_294_967_295;

/** Why a retention hold keeps a record: its status, or an explicit hold. */
export const retentionHoldSources = {
  status: 'status',
  explicit: 'explicit',
} as const;

export const RECORD_SEARCH_PAGE_SIZE = 25;
/**
 * System tag of solution-pack sample records. Records show it as the sample
 * badge instead of a tag chip.
 */
export const SAMPLE_SYSTEM_TAG = 'attricat.sample';
/** System tag Core keeps on records with at least one open rule finding. */
export const NEEDS_ATTENTION_SYSTEM_TAG = 'attricat.needs_attention';
/**
 * Longest system tag, in UTF-8 bytes, as the API's `MAX_TAG_LENGTH`; the
 * facet refuses a longer prefix.
 */
export const MAX_SYSTEM_TAG_BYTES = 128;
/** Most tags one system tag facet request lists; the API caps it at 100. */
export const SYSTEM_TAG_FACET_LIMIT = 50;
/**
 * Operators a record search filter compares an attribute value with; `isSet`
 * distinguishes an absent value from a present one.
 */
export const attributeFilterOperators = {
  eq: 'eq',
  contains: 'contains',
  startsWith: 'starts_with',
  gt: 'gt',
  gte: 'gte',
  lt: 'lt',
  lte: 'lte',
  isSet: 'is_set',
} as const;
/** Pause after typing before a relationship autocomplete searches. */
export const RELATIONSHIP_AUTOCOMPLETE_DEBOUNCE_MS = 250;
/**
 * The most target blueprints a relationship combobox searches at once;
 * beyond it, the person picks the blueprint to search.
 */
export const MAX_RELATIONSHIP_SEARCH_BLUEPRINTS = 4;
/** Most record IDs one label lookup may name; the API enforces the same. */
export const RECORD_LABEL_BATCH_SIZE = 100;
export const RECORD_CHANGES_PAGE_SIZE = 25;

/** Sections of a record shown in tabs, its values first. */
export const recordPreviewTabs = {
  data: 'data',
  dataQuality: 'data-quality',
  comments: 'comments',
  conversations: 'conversations',
  recordControl: 'record-control',
  systemAnnotations: 'system-annotations',
  exports: 'exports',
  /** Holds the tabs extensions add, one subtab each. */
  extensions: 'extensions',
} as const;
/** A built-in tab, or a tab an extension adds to the record. */
export type RecordPreviewTabKey =
  | (typeof recordPreviewTabs)[keyof typeof recordPreviewTabs]
  | ExtensionRecordTabKey;
/** The dialogs a record's actions open, one at a time. */
export const recordPreviewDialogs = {
  delete: 'delete',
  duplicate: 'duplicate',
  reverse: 'reverse',
} as const;
export type RecordPreviewDialog =
  (typeof recordPreviewDialogs)[keyof typeof recordPreviewDialogs];

export const RECORD_DRAWER_WIDTH = 480;

/** Separators for relationship target IDs stored in a single form field. */
export const RELATIONSHIP_ID_SEPARATOR = ',';
export const RELATIONSHIP_ID_JOINER = ', ';

export const attributeCardinalities = {
  one: 'one',
  many: 'many',
} as const;

/** How a self-referencing relationship may link records to each other. */
export const attributeHierarchies = {
  acyclic: 'acyclic',
  tree: 'tree',
} as const;

/** Record check predicates that walk a relationship. */
export const relationshipPredicateTypes = {
  acyclic: 'acyclic',
  linked: 'linked',
  referencedBy: 'referenced_by',
} as const;

/** The record schema keyword holding declarative record checks. */
export const recordSchemaChecksKeyword = 'x-attricat-checks';

export const attributeContextEditability = {
  all: 'all',
  default: 'default',
} as const;

/** When a generated attribute's numbering restarts at its start. */
export const generatedSequenceResets = {
  never: 'never',
  yearly: 'yearly',
  monthly: 'monthly',
  daily: 'daily',
} as const;

/**
 * Most records an Explorer tab opened from a relationship picker selects
 * and returns at once.
 */
export const MAX_RELATIONSHIP_PICKER_SELECTION = 50;

/** Most operations in one record batch, as the API's `MAX_RECORD_BATCH_OPERATIONS`. */
export const MAX_RECORD_BATCH_OPERATIONS = 50;

/** The `op` of a record batch operation (`POST /records/batch`). */
export const recordBatchOperations = {
  create: 'create',
  delete: 'delete',
} as const;

/**
 * How many records an Explorer tab opened from a relationship picker
 * returns, and what for: `filter` returns several for an Explorer filter
 * rather than a relationship field.
 */
export const relationshipPickerModes = {
  one: 'one',
  many: 'many',
  filter: 'filter',
} as const;

/**
 * How a relationship filter with several selected records matches, as the
 * API's `match`: a record linking to any of them, or to every one. Through a
 * reverse hop, such as orders by the items on their lines, different linking
 * records may cover different selected records.
 */
export const relationshipMatches = {
  any: 'any',
  all: 'all',
} as const;
export type RelationshipMatch =
  (typeof relationshipMatches)[keyof typeof relationshipMatches];
/**
 * Most selected records an `all` relationship filter may require, as the
 * API's `MAX_SELECTED_IDS`: each becomes its own test.
 */
export const maximumAllMatchSelections = 100;

/** Which way a movement record changes the balance of its target. */
export const movementDirections = {
  in: 'in',
  out: 'out',
} as const;

export const attributeContextFallbacks = {
  default: 'default',
  none: 'none',
} as const;

export const migrationIssueKinds = {
  removed: 'removed',
  valueTypeChanged: 'value_type_changed',
  relationshipTargetChanged: 'relationship_target_changed',
  relationshipCardinalityChanged: 'relationship_cardinality_changed',
  relationshipCardinalityConflict: 'relationship_cardinality_conflict',
  fileContractChanged: 'file_contract_changed',
  contextNotEditable: 'context_not_editable',
  attributeSchemaMismatch: 'attribute_schema_mismatch',
  missingRequired: 'missing_required',
} as const;

export const publicationStatuses = {
  notPublished: 'not_published',
  published: 'published',
} as const;

/** Why a record's approval in a channel ended. */
export const publicationWithdrawnReasons = {
  manual: 'manual',
  recordChanged: 'record_changed',
  checksFailed: 'checks_failed',
  contextChanged: 'context_changed',
} as const;

/** Whether a search's results share one blueprint version. */
export const resultVersionScopeKinds = {
  empty: 'empty',
  single: 'single',
  multiple: 'multiple',
} as const;

/** Why an approval stopped applying. */
export const approvalEndReasons = {
  contentChanged: 'content_changed',
  superseded: 'superseded',
} as const;

/** How the status change behind an approval was taken. */
export const approvalCauseKinds = {
  /** Along a declared edge. */
  transition: 'transition',
  /** An owner's or administrator's unlock outside the declared edges. */
  override: 'override',
} as const;

/** Why the server, rather than the writer, supplied a changed value. */
export const valueOrigins = {
  /** Copied from a related record by the attribute's `default_from`. */
  defaultFrom: 'default_from',
} as const;

/** The operation that wrote a status change. */
export const transitionOperations = {
  edit: 'edit',
  historyRestore: 'history_restore',
  blueprintMigration: 'blueprint_migration',
} as const;

/** How the write that changed a status arrived. */
export const transitionChannels = {
  person: 'person',
  apiToken: 'api_token',
  agent: 'agent',
  workflow: 'workflow',
  extension: 'extension',
  eventHandler: 'event_handler',
  system: 'system',
} as const;

/** Status coverage that locks or approves every other attribute. */
export const statusCoverageAll = 'all';

/** Separates a reusable attribute namespace from its code. */
export const REUSABLE_ATTRIBUTE_NAMESPACE_SEPARATOR = ':';

export const reusableSelectionTypes = {
  attribute: 'attribute',
  group: 'group',
} as const;

export type ReusableSelectionType =
  (typeof reusableSelectionTypes)[keyof typeof reusableSelectionTypes];

export const booleanFieldValues = {
  true: 'true',
  false: 'false',
} as const;

/** Example formats for scalar types whose built-in input is plain text. */
export const scalarValuePlaceholders: Partial<Record<string, string>> = {
  datetime: '2026-08-19T12:00:00Z',
  time: '09:30:00 America/New_York',
  json: '{\n  "key": "value"\n}',
};
export const JSON_EDITOR_MIN_ROWS = 4;

/** Number of contexts shown as tabs before the remainder moves to a menu. */
export const CONTEXT_TAB_LIMIT = 5;
export const CONTEXT_TAB_MIN_HEIGHT = 32;
export const CONTEXT_MENU_WIDTH = 180;

export const RELATIONSHIP_PICKER_ACTION_MIN_WIDTH = 300;

/** Why the server refuses a status transition (`denial_code`). */
export const statusTransitionDenialCodes = {
  forbidden: 'status_transition_forbidden',
  separationOfDuties: 'status_separation_of_duties',
  /** Also the API error code whose details list the unmet conditions. */
  conditionsUnmet: checkViolationErrorCodes.transitionConditionsUnmet,
} as const satisfies Record<string, ApiErrorCode>;
/** API error code for a write based on an outdated record version. */
export const STALE_RECORD_ERROR_CODE = 'stale_record' satisfies ApiErrorCode;
/** API error code for a write that leaves the record outside its JSON Schema. */
export const RECORD_SCHEMA_MISMATCH_ERROR_CODE =
  'record_schema_mismatch' satisfies ApiErrorCode;

/** API error code for a duplicate that would leave out a required unique value. */
export const DUPLICATE_NEEDS_UNIQUE_VALUES_ERROR_CODE =
  'duplicate_needs_unique_values' satisfies ApiErrorCode;

/** Matches editors of fields a migration asks the user to review. */
export const migrationReviewSelector = '[data-migration-review]';

/** How long a field shows that it was saved, and its save can be undone. */
export const RECENT_SAVE_DURATION_MS = 6000;
/**
 * Saves refused in a row because the record moved on, each resent on the
 * latest values since none of its fields changed, before the conflict is
 * shown instead. An extension recalculating fields after every save moves the
 * record once per save, not continuously.
 */
export const MAX_AUTOMATIC_REBASES = 3;

/** The events of a record's change stream, `GET /records/{id}/events`. */
export const recordStreamEvents = {
  changed: 'record.changed',
  deleted: 'record.deleted',
} as const;
/** Changes reported close together are refetched once. */
export const RECORD_CHANGE_BATCH_DELAY_MS = 250;

/** Where one inline field's change stands. */
export const fieldSaveStates = {
  saving: 'saving',
  saved: 'saved',
  unsaved: 'unsaved',
} as const;
export type FieldSaveState =
  (typeof fieldSaveStates)[keyof typeof fieldSaveStates];

/** How a save that conflicts with another editor's change is settled. */
export const conflictResolutions = {
  keepMine: 'keepMine',
  useTheirs: 'useTheirs',
} as const;
export type ConflictResolution =
  (typeof conflictResolutions)[keyof typeof conflictResolutions];

/** Stable keys for the placeholder rows shown while a form's fields load. */
export const fieldSkeletons = ['first', 'second', 'third'];

/** Padding of the record form's surface, which its action bar spans. */
export const recordFormPadding = 3;

/** The query parameter that picks a CSV export's separator. */
export const CSV_SEPARATOR_PARAM = 'separator';
