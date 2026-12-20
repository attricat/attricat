import { z } from 'zod';
import { grantKinds } from '../extensions/constants';

const installStates = [
  'review',
  'queued',
  'running',
  'completed',
  'failed',
] as const;
const packStates = [
  'pending',
  'installing',
  'completed',
  'skipped',
  'failed',
  'undone',
] as const;
const applicationStates = [
  'running',
  'completed',
  'failed',
  'invalid',
  'abandoned',
  'undone',
] as const;
const resourceKinds = [
  'blueprint',
  'presentation_asset',
  'workspace_setting',
  'prerequisite',
  'context',
  'publication_channel',
  'rule',
  'workflow',
  'saved_search',
  'sample_record',
] as const;
const blockerKinds = [
  'solution_packs',
  'blueprints',
  'rules',
  'workflows',
  'contexts',
  'linked_records',
  'retention_holds',
  'too_many_records',
] as const;

export const catalogEntrySchema = z.object({
  id: z.string(),
  name: z.string(),
  description: z.string(),
  /** Whether `catalogIconUrl` serves an icon for the pack. */
  has_icon: z.boolean(),
  repository: z.string(),
  default_prefix: z.string(),
  sample_data: z.boolean(),
  version: z.string().nullable(),
  prerequisites: z.array(
    z.object({ id: z.string(), name: z.string(), installed: z.boolean() }),
  ),
  installed: z
    .object({ version: z.string(), application_id: z.uuid() })
    .nullable(),
});
export type CatalogEntry = z.infer<typeof catalogEntrySchema>;

const installPackSchema = z.object({
  position: z.number(),
  pack_id: z.string(),
  name: z.string(),
  version: z.string(),
  prefix: z.string(),
  state: z.enum(packStates),
  plan_id: z.uuid().nullable(),
  application_id: z.uuid().nullable(),
  extension_installs: z.number(),
  completed_steps: z.number(),
  total_steps: z.number(),
});
export type InstallPack = z.infer<typeof installPackSchema>;

export const installSchema = z.object({
  id: z.uuid(),
  state: z.enum(installStates),
  include_sample_data: z.boolean(),
  diagnostic_code: z.string().nullable(),
  diagnostic_message: z.string().nullable(),
  diagnostic_details: z.unknown(),
  packs: z.array(installPackSchema),
});
export type Install = z.infer<typeof installSchema>;

export const planSchema = z.object({
  id: z.uuid(),
  pack_name: z.string(),
  ready: z.boolean(),
  sample_record_count: z.number(),
  actions: z.array(
    z.object({
      resource_kind: z.enum(resourceKinds),
      logical_key: z.string(),
      action: z.string(),
    }),
  ),
  conflicts: z.array(
    z.object({
      resource_kind: z.string(),
      logical_key: z.string(),
      reason_code: z.string(),
    }),
  ),
  extension_requirements: z.array(
    z.object({
      extension_id: z.string(),
      required: z.boolean(),
      status: z.string(),
      reason_code: z.string(),
      install: z
        .object({
          version: z.string(),
          repository: z.string(),
          grants: z.array(
            z.object({ kind: z.enum(grantKinds), id: z.string() }),
          ),
        })
        .nullable(),
    }),
  ),
});
export type Plan = z.infer<typeof planSchema>;

export const applicationSummarySchema = z.object({
  id: z.uuid(),
  pack_id: z.string(),
  pack_name: z.string(),
  pack_version: z.string(),
  state: z.enum(applicationStates),
  started_at: z.string(),
  completed_at: z.string().nullable(),
});
export type ApplicationSummary = z.infer<typeof applicationSummarySchema>;

export const applicationSchema = applicationSummarySchema.extend({
  readme_markdown: z.string().nullable(),
  setup_checklist: z
    .object({
      items: z.array(
        z.object({
          key: z.string(),
          title: z.string(),
          markdown: z.string(),
        }),
      ),
    })
    .nullable(),
});
export type Application = z.infer<typeof applicationSchema>;

const undoPackSchema = z.object({
  application_id: z.uuid(),
  pack_id: z.string(),
  name: z.string(),
  version: z.string(),
});

export const undoPreviewSchema = z.object({
  packs: z.array(undoPackSchema),
  kept_packs: z.array(undoPackSchema),
  resources: z.array(
    z.object({
      kind: z.enum(resourceKinds),
      code: z.string(),
      changed: z.boolean(),
    }),
  ),
  records: z.object({ sample: z.number(), added_or_changed: z.number() }),
  kept_extensions: z.array(z.string()),
  blockers: z.array(
    z.object({
      kind: z.enum(blockerKinds),
      count: z.number(),
      items: z.array(z.string()),
    }),
  ),
  fingerprint: z.string(),
});
export type UndoPreview = z.infer<typeof undoPreviewSchema>;
