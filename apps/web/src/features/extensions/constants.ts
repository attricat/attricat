export const defaultExtensionFrameHeight = 48;
export const extensionStartTimeout = 10_000;
export const extensionRuntimeRefetchInterval = 15_000;
/** Frame failures the host reports to the server, which counts them. */
export const frameFailureKinds = {
  startFailed: 'start_failed',
  stoppedWorking: 'stopped_working',
} as const;
export type FrameFailureKind =
  (typeof frameFailureKinds)[keyof typeof frameFailureKinds];
export const maximumExtensionFrameHeight = 2_048;
export const maximumExtensionStorageKeyBytes = 256;
export const maximumExtensionRequestBytes = 65_536;
export const maximumExtensionResponseBytes = 1_048_576;

export const minimumContributionKeyLength = 3;
export const maximumContributionKeyLength = 256;
export const contributionKeyPattern = /^[A-Za-z0-9._-]+:[A-Za-z0-9._-]+$/;
/** One contribution ID, the part of a key after the extension ID. */
export const contributionIdPattern = /^[A-Za-z0-9._-]{1,128}$/;
export const maximumExtensionCommandIdLength = 128;
/** Severities an extension may give the notifications it shows. */
export const notificationSeverities = [
  'success',
  'info',
  'warning',
  'error',
] as const;
/** Upper bound for extension-supplied notification text. */
export const maximumNotificationMessageLength = 512;
/** Upper bound for an extension-supplied picker title, in characters. */
export const maximumPickerTitleLength = 120;
/** Errors one `errors.describe` call may ask the texts of. */
export const maximumDescribedErrors = 1_000;
/** Upper bound for the blueprint code a record picker is restricted to. */
export const maximumRecordPickerBlueprintCodeLength = 128;
/** Blueprint codes, as the blueprint definition contract allows them. */
export const blueprintCodePattern = /^[A-Za-z0-9_-]+$/;
export const maximumExtensionStorageListLimit = 100;
export const supportedWorkspaceLayoutVersion = 1;
export const supportedOutletContextVersion = 1;
/** Version of the context an action's dialog or command receives. */
export const actionContextVersion = 1;
/** Mirrors the host's initial interactive selection bound. */
export const maximumActionSelection = 50;

/** Host-owned insertion points an extension contribution may target. */
/** How the Configuration tab edits an installation's configuration. */
export const configurationEditorModes = {
  /** The extension's own configuration editor. */
  visual: 'visual',
  json: 'json',
} as const;
export type ConfigurationEditorMode =
  (typeof configurationEditorModes)[keyof typeof configurationEditorModes];

export const extensionOutlets = {
  navigation: 'navigation',
  recordTab: 'record_tab',
  blueprintAttributeConfiguration: 'blueprint_attribute_configuration',
  recordAction: 'record_action',
  explorerRowAction: 'explorer_row_action',
  explorerTableCell: 'explorer_table_cell',
  blueprintDetailPanel: 'blueprint_detail_panel',
  explorerAction: 'explorer_action',
  explorerBulkAction: 'explorer_bulk_action',
  recordHeaderAction: 'record_header_action',
  recordAttributeAction: 'record_attribute_action',
  blueprintPanel: 'blueprint_panel',
  blueprintPublishCheck: 'blueprint_publish_check',
  auditEventPanel: 'audit_event_panel',
  dataHealthCard: 'data_health_card',
  actionDialog: 'action_dialog',
  exportMapping: 'export_mapping',
  attributeEditor: 'attribute_editor',
  /** An open record form; `form_assist` contributions propose its values. */
  recordForm: 'record_form',
  /**
   * The extension's own configuration editor on its management page, drawn
   * for an installation in any state and never listed in the runtime.
   */
  extensionConfiguration: 'extension_configuration',
} as const;
/**
 * Outlets that render an extension's actions as host-owned menu items or
 * buttons. An action runs no code of its own: choosing it opens one of the
 * extension's dialogs or calls one of its server commands.
 */
export const actionOutlets = [
  extensionOutlets.recordAction,
  extensionOutlets.recordHeaderAction,
  extensionOutlets.recordAttributeAction,
  extensionOutlets.explorerRowAction,
  extensionOutlets.explorerAction,
  extensionOutlets.explorerBulkAction,
] as const;
export type ActionOutlet = (typeof actionOutlets)[number];
/** Action outlets on a record page, whose actions act on that one record. */
export const recordPageActionOutlets: ReadonlySet<string> = new Set([
  extensionOutlets.recordAction,
  extensionOutlets.recordHeaderAction,
]);

/** What an interactive operation runs on, as its manifest declares. */
export const operationScopes = {
  selection: 'selection',
  blueprint: 'blueprint',
  search: 'search',
} as const;

/** Blueprint views whose `extensions` list places contributions. */
export const contributionViews = {
  detail: 'detail',
  table: 'table',
} as const;
export type ContributionView =
  (typeof contributionViews)[keyof typeof contributionViews];

/**
 * Outlets whose contributions a blueprint view places: they appear only on
 * blueprints whose view lists them, so the workspace layout does not arrange
 * them.
 */
export const viewPlacedOutlets: Readonly<Record<string, ContributionView>> = {
  [extensionOutlets.recordAction]: contributionViews.detail,
  [extensionOutlets.recordHeaderAction]: contributionViews.detail,
  [extensionOutlets.recordTab]: contributionViews.detail,
  [extensionOutlets.recordForm]: contributionViews.detail,
  [extensionOutlets.explorerRowAction]: contributionViews.table,
  [extensionOutlets.explorerBulkAction]: contributionViews.table,
  [extensionOutlets.explorerAction]: contributionViews.table,
};

export const contributionKinds = {
  route: 'route',
  navigation: 'navigation',
  embedded: 'embedded',
  action: 'action',
  panel: 'panel',
  dialog: 'dialog',
  tab: 'tab',
  cell: 'cell',
  editor: 'editor',
  formAssist: 'form_assist',
} as const;
/** How the host's call of a form assist ended. */
export const formAssistOutcomes = {
  answered: 'answered',
  failed: 'failed',
  timedOut: 'timed_out',
} as const;
/** How long a record form waits after a watched field changes. */
export const formAssistDebounceMs = 400;

/** Who draws a contribution that runs extension code. */
export const renderingModes = { frame: 'frame', native: 'native' } as const;
/** Host-owned ways a declared Explorer table cell shows its value. */
export const cellDisplayTypes = { number: 'number' } as const;
/** Mirror the manifest's bounds on a number cell's settings. */
export const maximumCellPrecision = 20;
export const maximumCellUnitLength = 16;
export const navigationGroups = ['promoted', 'grouped'] as const;
export const promotedNavigationGroup = 'promoted';

export const installationStates = {
  disabled: 'disabled',
  enabled: 'enabled',
  quarantined: 'quarantined',
} as const;
export type InstallationState =
  (typeof installationStates)[keyof typeof installationStates];

export const grantKinds = [
  'capability',
  'host_permission',
  'event_publish',
  'event_subscribe',
] as const;
export type GrantKind = (typeof grantKinds)[number];

export const lifecycleOperations = [
  'install',
  'configure',
  'grant',
  'revoke',
  'enable',
  'disable',
  'upgrade',
  'quarantine',
  'remove',
] as const;
export type LifecycleOperation = (typeof lifecycleOperations)[number];

export const manualQuarantineDiagnosticCode = 'manual_quarantine';
/** The media type of an extension archive. */
export const extensionArchiveMediaType = 'application/zstd';
export const extensionArchiveAccept = `.tar.zst,${extensionArchiveMediaType}`;
/** The sections of an installed extension's page, as its `tab` search value. */
export const installedExtensionTabs = {
  overview: 'overview',
  configuration: 'configuration',
  permissions: 'permissions',
  exports: 'exports',
  connections: 'connections',
  webhooks: 'webhooks',
  secrets: 'secrets',
  failures: 'failures',
  lifecycle: 'lifecycle',
} as const;
export type InstalledExtensionTab =
  (typeof installedExtensionTabs)[keyof typeof installedExtensionTabs];
export const githubRepositoryPrefix = /^github:/;
/** Where GitHub shows a repository, followed by `owner/repository`. */
export const githubWebOrigin = 'https://github.com/';
/** The optional prefix before the version a release tag names, as in `v1.2.0`. */
export const releaseTagVersionPrefix = /^v/;
export const releaseTagSeparator = '@';

/** Capabilities a contribution must hold before the host brokers a request. */
export const extensionCapabilities = {
  actionDialog: 'client.action_dialog',
  attricatRead: 'attricat.read',
  operationsCancel: 'client.operations.cancel',
  operationsRead: 'client.operations.read',
  operationsStart: 'client.operations.start',
  commands: 'client.commands',
  events: 'client.events',
  navigation: 'client.navigation',
  notification: 'client.notification',
  recordTab: 'client.record_tab',
  /** Asks the person to choose one record in a host-drawn dialog. */
  recordsPick: 'client.records.pick',
  /** Asks the person for a file, which becomes the input of a run. */
  filesUpload: 'client.files.upload',
  /** Asks the person to choose one blueprint in a host-drawn dialog. */
  blueprintsPick: 'client.blueprints.pick',
  refresh: 'client.refresh',
  storage: 'storage.extension',
} as const;

/** The capability that lets an extension's component read its secrets. */
export const secretsReadCapability = 'secrets.read';

/** Versioned host/frame MessageChannel protocol message types. */
export const extensionMessageTypes = {
  contextChanged: 'attricat:context-changed.v1',
  contextUpdate: 'attricat:context-update.v1',
  error: 'attricat:error.v1',
  handle: 'attricat:handle.v1',
  handled: 'attricat:handled.v1',
  init: 'attricat:init.v1',
  localeChanged: 'attricat:locale-changed.v1',
  localeUpdate: 'attricat:locale-update.v1',
  ready: 'attricat:ready.v1',
  request: 'attricat:request.v1',
  resize: 'attricat:resize.v1',
  response: 'attricat:response.v1',
  shutdown: 'attricat:shutdown.v1',
  themeChanged: 'attricat:theme-changed.v1',
  themeUpdate: 'attricat:theme-update.v1',
} as const;

/** Broker methods an extension frame can call through its MessagePort. */
export const extensionBrokerMethods = {
  attricatRead: 'attricat.read',
  command: 'command',
  dialogClose: 'dialog.close',
  operationsCancel: 'operations.cancel',
  operationsDownload: 'operations.download',
  operationsGet: 'operations.get',
  operationsList: 'operations.list',
  operationsStart: 'operations.start',
  navigate: 'navigate',
  notify: 'notify',
  /** Action dialogs only: asks for a file; answers with its upload or null. */
  filesPick: 'files.pick',
  errorsDescribe: 'errors.describe',
  /** Opens the host's record picker; answers with the chosen record or null. */
  recordsPick: 'records.pick',
  /** A blueprint's current published revision, narrowed to its attributes. */
  blueprintsGet: 'blueprints.get',
  /** Opens the host's blueprint picker; answers with the chosen blueprint or null. */
  blueprintsPick: 'blueprints.pick',
  refresh: 'refresh',
  /** Native attribute editors only: proposes the field's next value. */
  editorPropose: 'editor.propose',
  /** Configuration editors only: proposes the whole next configuration. */
  configurationPropose: 'configuration.propose',
} as const;
export const extensionStorageMethodPrefix = 'storage.';
export const operationMethodPrefix = 'operations.';
/** Mirrors the host's client idempotency-key bound for interactive runs. */
export const maximumOperationIdempotencyKeyLength = 64;
/** Visible ASCII only, matching the host's idempotency-key validation. */
export const operationIdempotencyKeyPattern = /^[\x21-\x7e]+$/;
export const extensionStorageOperations = [
  'get',
  'set',
  'delete',
  'list',
] as const;

/**
 * Protocol errors are returned to or thrown inside extension code; they are not
 * rendered by the host and therefore stay untranslated.
 */
export const extensionProtocolErrors = {
  blueprintRevisionOutsideContext:
    'Blueprint revision is outside this outlet context',
  hostRequestCancelled: 'Host request cancelled',
  hostRequestFailed: 'Host request failed',
  missingMountExport: 'Extension must export mount(root, attricat)',
  missingHandleExport: 'Extension must export handle(request, attricat)',
  attricatResponseTooLarge: 'Attricat response is too large',
  commandPayloadTooLarge: 'Command payload is too large',
  invalidStorageKey: 'Invalid storage key',
  operationInputTooLarge: 'Operation input is too large',
  selectionUnavailable: 'This contribution has no selection context',
  pickerOpen: 'A picker is already open',
  blueprintUnavailable: 'Blueprint is unknown or unreadable',
  refreshDenied: 'Refresh denied',
  requestDenied: 'Request denied',
  storageRequestDenied: 'Storage request denied',
  storageRequestTooLarge: 'Storage request is too large',
  storageValueTooLarge: 'Storage value is too large',
} as const;

/** Validation messages for workspace layout drafts; the page shows its own copy. */
export const layoutValidationMessages = {
  duplicateKeys: 'Contribution keys must be unique',
  hiddenAndOrdered: 'A contribution cannot be ordered and hidden',
  hiddenAndPromoted: 'A contribution cannot be hidden and promoted',
  invalidOutlet: 'Invalid outlet layout',
  multipleOutlets: 'A contribution can be configured in only one outlet',
  viewPlacedOutlet:
    'Blueprint views place record and Explorer contributions, not the workspace layout',
} as const;

// Components may read current record data or the exact blueprint revision named
// by the blueprint-configuration outlet. They cannot supply methods, query
// strings, arbitrary URLs, or credentials.
export const attricatReadPathPattern =
  /^\/api\/(?:records|records\/[0-9a-f-]{36}|blueprints\/[0-9a-f-]{36}\/versions\/[1-9][0-9]*)$/;
export const blueprintRevisionPathPattern =
  /^\/api\/blueprints\/([0-9a-f-]{36})\/versions\/([1-9][0-9]*)$/;

/** C0 and C1 control characters are rejected in extension storage keys. */
export const controlCharacterRanges = {
  c0End: 0x1f,
  c1Start: 0x7f,
  c1End: 0x9f,
} as const;

export const extensionCardMinWidth = 190;

/** What a frame shows in its place until its artifact has rendered. */
export const extensionFramePlaceholders = {
  /** A skeleton in a reserved area, for surfaces set apart from other content. */
  skeleton: 'skeleton',
  /**
   * Nothing: the frame takes no space until it measures content, then reveals
   * once. Slots repeated beside other content use it so nothing moves for a
   * frame that is still loading or renders nothing.
   */
  none: 'none',
} as const;
export type ExtensionFramePlaceholder =
  (typeof extensionFramePlaceholders)[keyof typeof extensionFramePlaceholders];

export const extensionFrameSkeletonLines = [
  { height: 20, width: '45%' },
  { height: 16, width: '75%' },
] as const;

export const extensionManagementTabIndex = {
  installed: 0,
  marketplace: 1,
  layout: 2,
  failures: 3,
} as const;

/**
 * Bounds of an extension secret, as the host accepts it: the name an
 * extension asks for in `secrets.get.v1` and the value stored under it.
 */
export const extensionSecretLimits = {
  nameBytes: 128,
  valueBytes: 65_536,
} as const;
export const extensionSecretNamePattern = /^[A-Za-z0-9._-]+$/;

/** Icons the host draws for actions and badges; extensions name one. */
export const hostIcons = [
  'alert',
  'calculator',
  'check',
  'clock',
  'download',
  'file',
  'info',
  'link',
  'refresh',
  'search',
  'send',
  'settings',
  'sparkles',
  'tag',
  'wand',
] as const;
export type HostIcon = (typeof hostIcons)[number];

/** Tones a field-note badge may take; `neutral` when an extension names none. */
export const fieldNoteTones = [
  'neutral',
  'info',
  'success',
  'warning',
  'error',
] as const;
export type FieldNoteTone = (typeof fieldNoteTones)[number];
export const defaultFieldNoteTone = 'neutral' satisfies FieldNoteTone;
/** Bounds of `contracts/extension-field-notes-v1.schema.json`, in characters. */
export const fieldNoteLimits = {
  badgeLabel: 24,
  badgeTooltip: 200,
  badgeAction: 128,
  note: 280,
  disabledReason: 200,
} as const;
/** Explorer rows whose field notes are asked for in one request. */
export const explorerFieldNotesChunkSize = 50;
/** How soon to ask again while a provider is still starting. */
export const fieldNotesRetryInterval = 3_000;
/** How many times to ask before showing what has arrived. */
export const maximumFieldNotesAttempts = 10;

/** Host-owned outlet capacities; extension manifests never choose them. */
export const outletCapacities = {
  actionBarPrimary: 1,
  actionBarSecondary: 3,
  navigationPromoted: 3,
  visibleContent: 3,
} as const;
