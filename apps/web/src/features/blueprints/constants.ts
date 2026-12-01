import type { TFunction } from 'i18next';
import type { BlueprintMigrationBatchStatus } from './schemas';

export const migrationBatchStatuses = {
  draft: 'draft',
  queued: 'queued',
  running: 'running',
  completed: 'completed',
  failed: 'failed',
  superseded: 'superseded',
} as const satisfies Record<string, BlueprintMigrationBatchStatus['status']>;

/** A relationship setting that names attributes of its target blueprint. */
export const targetReferenceSettings = {
  pickerFilter: 'picker_filter',
  targetScope: 'target_scope',
} as const;

/** What a blueprint describes: records, or attributes other blueprints include. */
export const blueprintKinds = {
  record: 'record',
  mixin: 'mixin',
} as const;

const knownBlueprintKinds: ReadonlySet<string> = new Set(
  Object.values(blueprintKinds),
);

/** A blueprint kind's label; a kind the web app does not know shows as is. */
export const blueprintKindLabel = (t: TFunction, kind: string) =>
  knownBlueprintKinds.has(kind) ? t(`blueprints.blueprintKinds.${kind}`) : kind;

/** Approves archival of stored values for attributes removed by a migration. */
export const archiveRemovalDisposition = 'archive';
export type RemovalDisposition = typeof archiveRemovalDisposition;

/** Publication channel option that publishes to every enabled channel. */
export const allPublicationChannels = 'all';

/** Version of the context payload handed to blueprint extension outlets. */

export const blueprintDetailTabs = {
  metadata: 0,
  revisionHistory: 1,
  compareDefinitions: 2,
  migrations: 3,
} as const;
export type BlueprintDetailTab =
  (typeof blueprintDetailTabs)[keyof typeof blueprintDetailTabs];
/** Tab names as the detail page's `tab` search parameter spells them. */
export const blueprintDetailTabNames = {
  metadata: 'metadata',
  revisionHistory: 'revisionHistory',
  compareDefinitions: 'compareDefinitions',
  migrations: 'migrations',
} as const satisfies { [Tab in keyof typeof blueprintDetailTabs]: Tab };
export type BlueprintDetailTabName = keyof typeof blueprintDetailTabs;

export const blueprintVersionMetadataTabs = {
  attributes: 0,
  views: 1,
  viewDefinition: 2,
  recordSchema: 3,
  includes: 4,
  publicationPolicy: 5,
} as const;
export type BlueprintVersionMetadataTab =
  (typeof blueprintVersionMetadataTabs)[keyof typeof blueprintVersionMetadataTabs];

/** Sandbox tab that edits sample values through the detail layout. */
export const sandboxEditTab = 'sandbox';
/** The view whose layout the sandbox tab edits with. */
export const sandboxEditView = 'detail';

export const blueprintFilterWidth = 420;
export const migrationProgressMinWidth = 150;
