import { Alert, Box, Divider, Paper, Stack, Typography } from '@mui/material';
import {
  createElement,
  lazy,
  Suspense,
  useContext,
  type ReactNode,
} from 'react';
import { useTranslation } from 'react-i18next';
import {
  viewBlockTypes,
  type Attribute,
  type ComponentReference,
  type EditorReference,
  type ViewDefinition,
  type ViewNode,
} from '../../records/api';
import {
  resolveIncomingRelationshipRenderer,
  resolveViewComponent,
} from './registry';
import { IncomingRelationshipListDisplay } from './IncomingRelationshipListDisplay';
import {
  isHiddenByDefault,
  type AttributeVisibilityScope,
} from '../../records/attributeVisibility';
import {
  ROOT_NODE_KEY,
  VIEW_EDIT_LAYOUT_SPACING,
  VIEW_FIELD_ROW_SPACING,
  VIEW_EDIT_TAB_PANEL_SPACING,
  VIEW_TAB_PANEL_SPACING,
  VIEW_LAYOUT_SPACING,
  VIEW_SECTION_PADDING,
} from '../constants';
import { ValueField, type ResolvedValue } from './ValueField';
import { ViewTabs } from './ViewTabs';
import { ViewAccordionSection } from './ViewAccordionSection';
import { lexiconText } from '../../lexicon/lexicon';
import { gridTemplateColumns } from '../gridColumns';
import { isLayoutView } from '../layoutView';
import { suffixText, type SuffixValues } from '../suffixes';
import { incomingDisplays } from '../schemas';
import { StagedIncomingContext } from '../stagedIncoming';
import { ownedRecordsNode } from '../ownedRecords';

// Loaded on demand, like the saved record's table: it reaches the record
// editors, which use the view registry.
const StagedIncomingTable = lazy(() =>
  import('./StagedIncomingTable').then(({ StagedIncomingTable }) => ({
    default: StagedIncomingTable,
  })),
);

export type RecordViewProps = {
  view?: ViewDefinition;
  attributes: readonly Attribute[];
  values: Record<string, ResolvedValue>;
  renderEditor?: (
    attribute: Attribute,
    component?: ComponentReference | null,
    editor?: EditorReference | null,
  ) => ReactNode;
  skipComponentId?: string;
  contextId?: string;
  recordId?: string;
  fallbackVisibilityScope?: AttributeVisibilityScope;
  /** Fields with errors, so collapsed layout blocks can point to them. */
  invalidFields?: ReadonlySet<string>;
  /** Lays grids out in one column regardless of the viewport, as in a narrow panel. */
  singleColumn?: boolean;
  /**
   * Shows lists of records linking here without their add, edit and delete
   * controls, as in a linked record's preview inside another record.
   */
  readOnly?: boolean;
  /** Values of the layout's `suffix` paths, which fields show after a number. */
  suffixValues?: SuffixValues;
  /** Each field is a row labelled beside its value, so rows sit closer. */
  fieldRows?: boolean;
};

export const RecordView = ({
  view,
  attributes,
  values,
  renderEditor,
  skipComponentId,
  contextId,
  recordId,
  fallbackVisibilityScope,
  invalidFields,
  singleColumn = false,
  readOnly = false,
  suffixValues,
  fieldRows = false,
}: RecordViewProps) => {
  const { t } = useTranslation();
  const staged = useContext(StagedIncomingContext);
  const spacing = renderEditor ? VIEW_EDIT_LAYOUT_SPACING : VIEW_LAYOUT_SPACING;
  const rowSpacing = fieldRows ? VIEW_FIELD_ROW_SPACING : spacing;
  const byCode = new Map(
    attributes.map((attribute) => [attribute.code, attribute]),
  );
  const fallback: ViewNode[] = attributes
    .filter(
      (attribute) =>
        !fallbackVisibilityScope ||
        !isHiddenByDefault(attribute, fallbackVisibilityScope),
    )
    .map((attribute) => ({
      type: viewBlockTypes.field,
      field: attribute.code,
    }));
  // Whether a block shows anything: a layout whose fields are all left out,
  // such as those a new record cannot fill yet, would be an empty frame.
  // Headings, text and dividers only decorate what is around them.
  const rendersContent = (node: ViewNode): boolean => {
    if (node.component && !resolveViewComponent(node.component)) return true;
    if (skipComponentId && node.component?.id === skipComponentId) return false;
    switch (node.type) {
      case viewBlockTypes.heading:
      case viewBlockTypes.text:
      case viewBlockTypes.divider:
        return false;
      case viewBlockTypes.stack:
      case viewBlockTypes.section:
      case viewBlockTypes.grid:
        return node.children.some(rendersContent);
      case viewBlockTypes.tabs:
        return node.tabs.some((tab) => tab.children.some(rendersContent));
      case viewBlockTypes.accordion:
        return node.sections.some((section) =>
          section.children.some(rendersContent),
        );
      case viewBlockTypes.incomingRelationshipList:
        return Boolean(
          recordId ||
          (staged && node.display === incomingDisplays.table && node.editable),
        );
      case viewBlockTypes.field:
      case viewBlockTypes.relationshipList:
        return byCode.has(node.field);
      default:
        return true;
    }
  };
  const renderNodes = (nodes: ViewNode[]): ReactNode => (
    <Stack spacing={rowSpacing}>
      {nodes.map((node, index) => renderNode(node, `${node.type}-${index}`))}
    </Stack>
  );
  const renderNode = (node: ViewNode, key: string): ReactNode => {
    if (node.component && !resolveViewComponent(node.component)) {
      return (
        <Alert key={key} severity="warning">
          {t('views.unableToRenderComponent')}
        </Alert>
      );
    }
    if (skipComponentId && node.component?.id === skipComponentId) return null;
    if (
      (node.type === viewBlockTypes.stack ||
        node.type === viewBlockTypes.section ||
        node.type === viewBlockTypes.grid ||
        node.type === viewBlockTypes.tabs ||
        node.type === viewBlockTypes.accordion) &&
      !rendersContent(node)
    )
      return null;
    if (node.type === viewBlockTypes.heading)
      return (
        <Typography component="h2" key={key} variant="h5">
          {node.text}
        </Typography>
      );
    if (node.type === viewBlockTypes.text)
      return (
        <Typography color="textSecondary" key={key}>
          {node.text}
        </Typography>
      );
    if (node.type === viewBlockTypes.divider) return <Divider key={key} />;
    if (node.type === viewBlockTypes.grid)
      return (
        <Box
          key={key}
          sx={{
            columnGap: spacing,
            display: 'grid',
            rowGap: rowSpacing,
            gridTemplateColumns: singleColumn
              ? '1fr'
              : gridTemplateColumns(node.columns),
          }}
        >
          {node.children.map((child, index) =>
            renderNode(child, `${key}-${index}`),
          )}
        </Box>
      );
    if (node.type === viewBlockTypes.section)
      return (
        <Paper key={key} sx={{ p: VIEW_SECTION_PADDING }}>
          {renderNodes(node.children)}
        </Paper>
      );
    if (node.type === viewBlockTypes.tabs)
      return (
        <Box key={key}>
          <ViewTabs
            invalidFields={invalidFields}
            panelSpacing={
              renderEditor
                ? VIEW_EDIT_TAB_PANEL_SPACING
                : VIEW_TAB_PANEL_SPACING
            }
            render={renderNodes}
            tabs={node.tabs.filter((tab) => tab.children.some(rendersContent))}
          />
        </Box>
      );
    if (node.type === viewBlockTypes.accordion)
      return (
        <Box key={key}>
          {node.sections
            .filter((section) => section.children.some(rendersContent))
            .map((section) => (
              <ViewAccordionSection
                invalidFields={invalidFields}
                key={section.label}
                label={section.label}
                nodes={section.children}
              >
                {renderNodes(section.children)}
              </ViewAccordionSection>
            ))}
        </Box>
      );
    if (node.type === viewBlockTypes.stack)
      return (
        <Stack key={key} spacing={rowSpacing}>
          {node.children.map((child, index) =>
            renderNode(child, `${key}-${index}`),
          )}
        </Stack>
      );
    if (node.type === viewBlockTypes.incomingRelationshipList) {
      // A record being created can be given the records linking to it in
      // its editable tables; they are created together with it.
      if (
        !recordId &&
        staged &&
        node.display === incomingDisplays.table &&
        node.editable
      )
        return (
          <Suspense fallback={null} key={key}>
            <StagedIncomingTable node={node} />
          </Suspense>
        );
      // Nothing links to a record before it is saved, so a create form
      // leaves the list out.
      if (!recordId) return null;
      const Renderer =
        resolveIncomingRelationshipRenderer(node.component) ??
        IncomingRelationshipListDisplay;
      // Registered renderers receive the label already resolved.
      return createElement(Renderer, {
        recordId,
        key,
        node: {
          ...node,
          label: lexiconText(node.label),
          ...(readOnly && { editable: false }),
        },
      });
    }
    if (
      node.type === viewBlockTypes.field ||
      node.type === viewBlockTypes.relationshipList
    ) {
      const attribute = byCode.get(node.field);
      // The records that are part of this one show as their table.
      const owned = attribute && ownedRecordsNode(attribute);
      if (owned) return renderNode(owned, key);
      return attribute ? (
        <ValueField
          attribute={attribute}
          component={node.component}
          contextId={contextId}
          editor={node.type === viewBlockTypes.field ? node.editor : undefined}
          recordId={recordId}
          key={key}
          fieldRows={fieldRows}
          renderEditor={renderEditor}
          resolved={values[attribute.code]}
          suffix={
            node.type === viewBlockTypes.field
              ? suffixText(node.suffix, suffixValues)
              : undefined
          }
        />
      ) : null;
    }
    return null;
  };

  if (!isLayoutView(view)) return <>{renderNodes(fallback)}</>;

  return <>{renderNode(view, ROOT_NODE_KEY)}</>;
};
