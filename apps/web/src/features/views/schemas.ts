import { z } from 'zod';
import { MAX_COMPONENT_PROTOCOL_VERSION } from '../records/constants';
import { MAX_GRID_COLUMNS } from './constants';

export const viewBlockTypes = {
  dropdownOption: 'dropdown_option',
  pageTitle: 'page_title',
  stack: 'stack',
  grid: 'grid',
  section: 'section',
  tabs: 'tabs',
  accordion: 'accordion',
  heading: 'heading',
  text: 'text',
  divider: 'divider',
  field: 'field',
  relationshipList: 'relationship_list',
  incomingRelationshipList: 'incoming_relationship_list',
  table: 'table',
  explorer: 'explorer',
  quickCreate: 'quick_create',
  linkedCreate: 'linked_create',
} as const;

/** Named views with platform meaning that this app reads by name. */
export const namedViews = {
  detail: 'detail',
  quickCreate: 'quick_create',
  linkedCreate: 'linked_create',
} as const;

/** How an `incoming_relationship_list` shows the records linking to a record. */
export const incomingDisplays = {
  links: 'links',
  table: 'table',
} as const;

/** Whether a record page shows its Data tab (`record_tabs.data`). */
export const recordDataTabs = {
  shown: 'shown',
  hidden: 'hidden',
} as const;

/** How a record page arranges the tabs `views.detail.extensions` places. */
export type RecordTabs = {
  /** The `<extension-id>/<contribution-id>` tab the page opens on, first. */
  default?: string;
  /** `hidden` leaves out the Data tab while the default tab is available. */
  data?: (typeof recordDataTabs)[keyof typeof recordDataTabs];
  /** The extensions tab's label; `{{…}}` references use the lexicon. */
  label?: string;
};

export type ComponentReference = {
  id: string;
  version: number;
  props: Record<string, unknown>;
};
/** An extension's attribute editor a detail field names. */
export type EditorReference = ComponentReference & { extension_id: string };
export type ViewNode =
  | {
      type: 'stack' | 'section';
      children: ViewNode[];
      component?: ComponentReference | null;
    }
  | {
      type: 'grid';
      children: ViewNode[];
      /** Columns on wide screens; `DEFAULT_GRID_COLUMNS` when omitted. */
      columns?: number;
      component?: ComponentReference | null;
    }
  | {
      type: 'tabs';
      tabs: { label: string; children: ViewNode[] }[];
      component?: ComponentReference | null;
    }
  | {
      type: 'accordion';
      sections: { label: string; children: ViewNode[] }[];
      component?: ComponentReference | null;
    }
  | {
      type: 'heading' | 'text';
      text: string;
      component?: ComponentReference | null;
    }
  | { type: 'divider'; component?: ComponentReference | null }
  | {
      type: 'field';
      field: string;
      component?: ComponentReference | null;
      editor?: EditorReference | null;
      /** Paths read for a unit shown after a number; the first with a value is shown. */
      suffix?: string[];
    }
  | {
      type: 'relationship_list';
      field: string;
      component?: ComponentReference | null;
    }
  | {
      type: 'incoming_relationship_list';
      label: string;
      relationships: {
        source_blueprint: string;
        field: string;
        /** `false` leaves out this relationship's New button. */
        create?: boolean;
      }[];
      page_size: number;
      display?: (typeof incomingDisplays)[keyof typeof incomingDisplays];
      editable?: boolean;
      columns?: string[];
      /** With links, `false` leaves out every New button. */
      create?: boolean;
      component?: ComponentReference | null;
      /**
       * Set by the web app for an `owned_records` field's table, whose columns
       * come from the owned blueprint's table view; never sent by the API.
       */
      ownedRecords?: boolean;
    };
export type ViewDefinition =
  | {
      type: 'dropdown_option';
      fields: string[];
      separator?: string;
    }
  | {
      type: 'page_title';
      fields: string[];
      separator?: string;
    }
  | {
      type: 'table';
      columns?: {
        field: string;
        label?: string | null;
        renderer?: ComponentReference | null;
        link?: boolean;
        suffix?: string[];
      }[];
      component?: ComponentReference | null;
    }
  | { type: 'explorer'; browse_by?: string | false | null; listed?: boolean }
  | QuickCreateView
  | LinkedCreateView
  | (Exclude<
      ViewNode,
      {
        type:
          | 'heading'
          | 'text'
          | 'divider'
          | 'field'
          | 'relationship_list'
          | 'incoming_relationship_list';
      }
    > & { record_tabs?: RecordTabs });

/** The fields a record's quick-create form shows (`views.quick_create`). */
export type QuickCreateView = { type: 'quick_create'; fields: string[] };
/** A source record that links to this one through its relationship `field`. */
export type LinkedCreateAction = { source_blueprint: string; field: string };
/** "New {source}" actions on a record's page (`views.linked_create`). */
export type LinkedCreateView = {
  type: 'linked_create';
  actions: LinkedCreateAction[];
};

/** A view's list of the records linking to the record, as links or a table. */
export type IncomingRelationshipListNode = Extract<
  ViewNode,
  { type: typeof viewBlockTypes.incomingRelationshipList }
>;

export const jsonObjectSchema = z.record(z.string(), z.unknown());
const componentReferenceSchema = z.object({
  id: z.string().regex(/^[a-z][a-z0-9_-]*(\.[a-z][a-z0-9_-]*)*$/),
  // Rust stores component protocol versions as u32; reject values that would
  // otherwise overflow the API contract.
  version: z.number().int().positive().max(MAX_COMPONENT_PROTOCOL_VERSION),
  props: jsonObjectSchema.nullish().transform((props) => props ?? {}),
});
// Editor IDs are extension contribution IDs.
const editorReferenceSchema = componentReferenceSchema.extend({
  extension_id: z.string().regex(/^[A-Za-z0-9._-]{1,128}$/),
  id: z.string().regex(/^[A-Za-z0-9._-]{1,128}$/),
});
/**
 * Blocks that lay out child nodes; they may appear nested in a view or as a
 * view's root. Built on demand because they refer back to `viewNodeSchema`.
 */
const containerBlockSchemas = () =>
  [
    z.object({
      type: z.literal(viewBlockTypes.stack),
      children: z.array(viewNodeSchema),
      component: componentReferenceSchema.nullish(),
    }),
    z.object({
      type: z.literal(viewBlockTypes.grid),
      children: z.array(viewNodeSchema),
      columns: z.number().int().min(1).max(MAX_GRID_COLUMNS).optional(),
      component: componentReferenceSchema.nullish(),
    }),
    z.object({
      type: z.literal(viewBlockTypes.section),
      children: z.array(viewNodeSchema),
      component: componentReferenceSchema.nullish(),
    }),
    z.object({
      type: z.literal(viewBlockTypes.tabs),
      tabs: z.array(
        z.object({ label: z.string(), children: z.array(viewNodeSchema) }),
      ),
      component: componentReferenceSchema.nullish(),
    }),
    z.object({
      type: z.literal(viewBlockTypes.accordion),
      sections: z.array(
        z.object({ label: z.string(), children: z.array(viewNodeSchema) }),
      ),
      component: componentReferenceSchema.nullish(),
    }),
  ] as const;
const viewNodeSchema: z.ZodType<ViewNode> = z.lazy(() =>
  z.discriminatedUnion('type', [
    ...containerBlockSchemas(),
    z.object({
      type: z.literal(viewBlockTypes.heading),
      text: z.string(),
      component: componentReferenceSchema.nullish(),
    }),
    z.object({
      type: z.literal(viewBlockTypes.text),
      text: z.string(),
      component: componentReferenceSchema.nullish(),
    }),
    z.object({
      type: z.literal(viewBlockTypes.divider),
      component: componentReferenceSchema.nullish(),
    }),
    z.object({
      type: z.literal(viewBlockTypes.field),
      field: z.string(),
      component: componentReferenceSchema.nullish(),
      editor: editorReferenceSchema.nullish(),
      suffix: z.array(z.string()).optional(),
    }),
    z.object({
      type: z.literal(viewBlockTypes.relationshipList),
      field: z.string(),
      component: componentReferenceSchema.nullish(),
    }),
    z.object({
      type: z.literal(viewBlockTypes.incomingRelationshipList),
      label: z.string(),
      relationships: z.array(
        z.object({
          source_blueprint: z.string(),
          field: z.string(),
          create: z.boolean().optional(),
        }),
      ),
      page_size: z.number().int().positive(),
      display: z
        .enum([incomingDisplays.links, incomingDisplays.table])
        .optional(),
      editable: z.boolean().optional(),
      columns: z.array(z.string()).optional(),
      create: z.boolean().optional(),
      component: componentReferenceSchema.nullish(),
    }),
  ]),
);
const recordTabsSchema = z.object({
  default: z.string().optional(),
  data: z.enum([recordDataTabs.shown, recordDataTabs.hidden]).optional(),
  label: z.string().optional(),
});
/** A `dropdown_option` or `page_title` view: field values joined into one label. */
export const fieldListViewSchema = z.object({
  fields: z.array(z.string()),
  separator: z.string().optional(),
});
const viewDefinitionSchema: z.ZodType<ViewDefinition> = z.lazy(() =>
  z.union([
    fieldListViewSchema.extend({
      type: z.literal(viewBlockTypes.dropdownOption),
    }),
    fieldListViewSchema.extend({
      type: z.literal(viewBlockTypes.pageTitle),
    }),
    z.object({
      type: z.literal(viewBlockTypes.table),
      columns: z
        .array(
          z.object({
            field: z.string(),
            label: z.string().nullable().optional(),
            renderer: componentReferenceSchema.nullish(),
            /** Values link to the records they come from. */
            link: z.boolean().optional(),
            /** Paths read for a unit shown after each number. */
            suffix: z.array(z.string()).optional(),
          }),
        )
        .nullish()
        .transform((columns) => columns ?? undefined),
      component: componentReferenceSchema.nullish(),
    }),
    z.object({
      type: z.literal(viewBlockTypes.explorer),
      browse_by: z.union([z.string(), z.literal(false)]).nullish(),
      listed: z.boolean().optional(),
    }),
    z.object({
      type: z.literal(viewBlockTypes.quickCreate),
      fields: z.array(z.string()),
    }),
    z.object({
      type: z.literal(viewBlockTypes.linkedCreate),
      actions: z.array(
        z.object({ source_blueprint: z.string(), field: z.string() }),
      ),
    }),
    // A layout view's root also arranges the record page's extension tabs.
    ...containerBlockSchemas().map((schema) =>
      schema.extend({ record_tabs: recordTabsSchema.optional() }),
    ),
  ]),
);
export const viewsSchema = z.record(z.string(), viewDefinitionSchema);
