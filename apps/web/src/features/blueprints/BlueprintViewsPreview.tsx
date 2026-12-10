import {
  Alert,
  Box,
  IconButton,
  Paper,
  Stack,
  Tab,
  Tabs,
  Tooltip,
} from '@mui/material';
import { CodeXmlIcon, InfoIcon } from 'lucide-react';
import { useQuery } from '@tanstack/react-query';
import { createElement, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../components/iconSizes';
import { scanYaml, type YamlOutline } from '../../components/yamlOutline';
import { useTabAccessibility } from '../../components/useTabAccessibility';
import {
  attributeTarget,
  definitionSectionAt,
  definitionSectionKinds,
  viewDefinition,
} from '../definition-editor/definitionNavigation';
import {
  useDefinitionCursor,
  useDeselectDefinition,
  useRevealDefinition,
} from '../definition-editor/definitionReveal';
import type {
  Attribute,
  Blueprint,
  ComponentReference,
  JsonSchema,
  ViewDefinition,
} from '../records/api';
import { FieldDiagnosticsContext } from '../records/fieldDiagnostics';
import { resolvedRecordPreviewOptions } from '../records/queryOptions';
import { attributeLabel } from '../records/recordDisplay';
import { useRecordContextSelection } from '../records/useRecordContexts';
import { useBlueprintFieldDiagnostics } from '../records/useBlueprintFieldDiagnostics';
import { EditableRecordLayout } from '../views/components/EditableRecordLayout';
import { AttributeValue } from '../views/components/values/AttributeValue';
import { RecordFieldRow } from '../records/components/RecordFieldRow';
import { fieldLabelAttribute } from '../records/components/recordFieldRowLayout';
import { RecordWritesContext } from '../views/recordWrites';
import {
  FieldRevealContext,
  RevealFieldContext,
  useFieldReveal,
} from '../views/fieldReveal';
import {
  resolveEditComponent,
  resolveValueRenderer,
} from '../views/components/registry';
import {
  headingEditableAttributes,
  unplacedEditableAttributes,
} from '../records/recordFormAttributes';
import { viewTitle } from '../visual-editor/viewTitle';
import { sandboxEditTab, sandboxEditView } from './constants';
import { PreviewRecordPicker } from './PreviewRecordPicker';
import {
  isSandboxEditable,
  mergePreviewValues,
  previewRecordValues,
} from './previewRecordValues';
import { RenderedBlueprintView } from './RenderedBlueprintView';
import { SandboxAttributeEditor } from './SandboxAttributeEditor';
import { sandboxValidation, sandboxValuesForFields } from './sandboxValues';

type ViewTab = readonly [name: string, view: ViewDefinition | undefined];

/**
 * The sandbox editor comes first. It lays fields out as the record page
 * does, so it stands for the detail view, which has no tab of its own.
 */
const viewTabs = (views: Blueprint['views']): ViewTab[] => [
  [sandboxEditTab, views.detail],
  ...Object.entries(views).filter(([name]) => name !== sandboxEditView),
];

export const BlueprintViewsPreview = ({
  attributes,
  blueprintCode,
  definition,
  recordSchema,
  revision,
  views,
}: {
  attributes: readonly Attribute[];
  /** Offers the blueprint's existing records to preview the views with. */
  blueprintCode?: string;
  /** The definition source, for what only it records, such as unique keys. */
  definition?: string;
  recordSchema?: JsonSchema | null;
  /** The saved revision shown, whose enabled data quality rules apply. */
  revision?: { id: string; version: number };
  views: Blueprint['views'];
}) => {
  const { t } = useTranslation();
  const tabId = useTabAccessibility();
  const [fields, setFields] = useState<Record<string, string>>({});
  const tabs = viewTabs(views);
  const [selectedView, setSelectedView] = useState(tabs[0][0]);
  const activeViewIndex = Math.max(
    0,
    tabs.findIndex(([name]) => name === selectedView),
  );
  const [activeViewName, activeView] = tabs[activeViewIndex];
  // A chosen record fills the sandbox and lends its relationships and files.
  const [recordId, setRecordId] = useState<string>();
  const { contextId, contexts, setSelectedContext } =
    useRecordContextSelection();
  const record = useQuery(
    resolvedRecordPreviewOptions(
      recordId ?? '',
      recordId ? (contextId ?? null) : null,
    ),
  );
  const recordValues = useMemo(
    () =>
      record.data && recordId
        ? previewRecordValues(attributes, record.data.values)
        : undefined,
    [attributes, record.data, recordId],
  );
  // Fills the sandbox once for each record and context it is shown in.
  const recordKey = recordValues && `${recordId}:${contextId}`;
  const [filledFrom, setFilledFrom] = useState<string>();
  if (recordKey !== filledFrom) {
    setFilledFrom(recordKey);
    if (recordValues) setFields(recordValues.fields);
  }
  const chooseRecord = (id: string | undefined) => {
    setRecordId(id);
    if (!id) {
      setFields({});
      setFilledFrom(undefined);
    }
  };
  const sandboxValues = sandboxValuesForFields(attributes, fields);
  const values = recordValues
    ? mergePreviewValues(attributes, sandboxValues, recordValues.linked)
    : sandboxValues;
  const previewRecordId = recordValues ? recordId : undefined;
  const validation = sandboxValidation(attributes, fields, recordSchema);
  const diagnostics = useBlueprintFieldDiagnostics({
    attributes,
    recordSchema,
    definition,
    revision,
  });
  const revealDefinition = useRevealDefinition();
  const deselectDefinition = useDeselectDefinition();
  // Field details buttons are on by default here, where blueprints are built.
  const [detailsHidden, setDetailsHidden] = useState(false);
  const fieldDiagnostics = useMemo(() => {
    // Codes lead into the definition here, not to the blueprint's page.
    const shown = { ...diagnostics, blueprint: undefined, detailsHidden };
    if (!revealDefinition || definition === undefined) return shown;
    // Every field asks on each render, so the definition is scanned once.
    let outline: YamlOutline | undefined;
    return {
      ...shown,
      showInDefinition: (code: string) => {
        outline ??= scanYaml(definition);
        const target = attributeTarget(outline, code);
        return target && (() => revealDefinition(target));
      },
    };
  }, [definition, detailsHidden, diagnostics, revealDefinition]);
  // The sandbox editor lays fields out like the detail view.
  const viewName =
    activeViewName === sandboxEditTab ? sandboxEditView : activeViewName;
  const activeViewTarget =
    revealDefinition && definition !== undefined
      ? viewDefinition(definition, viewName)
      : undefined;
  const fieldsRef = useRef<HTMLDivElement>(null);
  const { request: revealRequest, reveal: revealField } =
    useFieldReveal(fieldsRef);

  // Follows the editor's cursor: an attribute shows in the sandbox editor,
  // a view in its tab, and the field either names is scrolled to.
  const cursor = useDefinitionCursor();
  const section = useMemo(
    () =>
      cursor === undefined || definition === undefined
        ? undefined
        : definitionSectionAt(definition, cursor),
    [cursor, definition],
  );
  const followedCode =
    section?.kind === definitionSectionKinds.attribute
      ? section.code
      : section?.field;
  const sectionKey = section && JSON.stringify(section);
  // A second click on the selected field's label deselects it, until the
  // cursor moves on or the label is clicked again.
  const [deselectedSection, setDeselectedSection] = useState<string>();
  const selectedCode =
    sectionKey !== undefined && sectionKey === deselectedSection
      ? undefined
      : followedCode;
  const sectionView =
    section?.kind === definitionSectionKinds.view ? section.name : undefined;
  const [followedSection, setFollowedSection] = useState<string>();
  const [followedView, setFollowedView] = useState<string>();
  if (sectionKey !== followedSection) {
    setFollowedSection(sectionKey);
    setFollowedView(sectionView);
    if (section?.kind === definitionSectionKinds.attribute)
      setSelectedView(sandboxEditTab);
    // Arriving at a view shows its tab, the sandbox editor for the detail
    // view.
    else if (sectionView !== undefined) {
      const tab =
        sectionView === sandboxEditView ? sandboxEditTab : sectionView;
      if (
        (sectionView !== followedView || tab !== activeViewName) &&
        tabs.some(([name]) => name === tab)
      )
        setSelectedView(tab);
    }
    if (followedCode) revealField(followedCode, { focus: false });
  }
  const updateField = (code: string, value: string) =>
    setFields((current) => ({ ...current, [code]: value }));
  // Display components on the detail layout edit with their paired editor,
  // in rows like the record page's.
  const renderEditor = (
    attribute: Attribute,
    component?: ComponentReference | null,
  ) => {
    if (previewRecordId && !isSandboxEditable(attribute)) {
      // The sandbox cannot edit links; it shows the chosen record's.
      return (
        <RecordFieldRow
          attribute={attribute}
          readOnly
          recordId={previewRecordId}
          resolved={values[attribute.code]}
        >
          {/* Marks where the field is, to lead to it from a connected field. */}
          <Box data-field-code={attribute.code}>
            {createElement(resolveValueRenderer(component) ?? AttributeValue, {
              attribute,
              component,
              contextId: contextId ?? undefined,
              recordId: previewRecordId,
              value: values[attribute.code]?.value,
            })}
          </Box>
        </RecordFieldRow>
      );
    }
    const value = fields[attribute.code] ?? '';
    return (
      <RecordFieldRow
        attribute={attribute}
        empty={value === ''}
        quiet
        recordId={previewRecordId}
        resolved={values[attribute.code]}
      >
        <Box data-field-code={attribute.code}>
          <SandboxAttributeEditor
            attribute={attribute}
            component={resolveEditComponent(component) ?? component}
            error={validation.fieldErrors[attribute.code]}
            onChange={(next) => updateField(attribute.code, next)}
            value={value}
          />
        </Box>
      </RecordFieldRow>
    );
  };
  const editable = attributes.filter((attribute) => !attribute.readonly);
  // Labels of fields the definition declares, which a click shows there; one
  // from a mixin, say, is declared elsewhere and so does not look clickable.
  const revealableLabels = attributes
    .filter(({ code }) => fieldDiagnostics.showInDefinition?.(code))
    .map(({ code }) => `& [${fieldLabelAttribute}=${JSON.stringify(code)}]`)
    .join(', ');

  return (
    <>
      {blueprintCode && contextId && (
        <PreviewRecordPicker
          blueprintCode={blueprintCode}
          contextId={contextId}
          contexts={contexts.data ?? []}
          onContextChange={setSelectedContext}
          onRecordChange={chooseRecord}
          recordId={recordId}
        />
      )}
      {record.error && (
        <Alert severity="error" sx={{ mt: 1 }}>
          {t('blueprints.previewRecord.unavailable')}
        </Alert>
      )}
      {recordValues && recordValues.unfit.length > 0 && (
        <Alert severity="info" sx={{ mt: 1 }}>
          {t('blueprints.previewRecord.unfit', {
            attributes: recordValues.unfit
              .map((code) => {
                const attribute = attributes.find(
                  (candidate) => candidate.code === code,
                );
                return attribute ? attributeLabel(attribute) : code;
              })
              .join(', '),
          })}
        </Alert>
      )}
      <Stack direction="row" sx={{ alignItems: 'center', mt: 1 }}>
        <Tabs
          allowScrollButtonsMobile
          onChange={(_, value: string) => setSelectedView(value)}
          scrollButtons="auto"
          sx={{ flexGrow: 1, minWidth: 0 }}
          value={activeViewName}
          variant="scrollable"
        >
          {tabs.map(([name], index) => (
            <Tab
              {...tabId.tab(index)}
              key={name}
              label={
                name === sandboxEditTab
                  ? t('blueprints.sandboxEdit')
                  : viewTitle(t, name)
              }
              value={name}
            />
          ))}
        </Tabs>
        <Tooltip title={t('records.showFieldDetails')}>
          <IconButton
            aria-label={t('records.showFieldDetails')}
            aria-pressed={!detailsHidden}
            color={detailsHidden ? 'default' : 'primary'}
            onClick={() => setDetailsHidden(!detailsHidden)}
            size="small"
          >
            <InfoIcon aria-hidden size={compactIconSize} />
          </IconButton>
        </Tooltip>
        {activeViewTarget && (
          <Tooltip
            title={t('definitionEditor.preview.showView', {
              view: viewTitle(t, viewName),
            })}
          >
            <IconButton
              aria-label={t('definitionEditor.preview.showView', {
                view: viewTitle(t, viewName),
              })}
              onClick={() => revealDefinition?.(activeViewTarget)}
              size="small"
            >
              <CodeXmlIcon size={compactIconSize} />
            </IconButton>
          </Tooltip>
        )}
      </Stack>
      <Paper
        {...tabId.panel(activeViewIndex)}
        onClick={(event) => {
          // A click on a field's label shows it in the definition; one in
          // its value works the field, as on the record page. The label's
          // type icon opens the field's details instead.
          const target = event.target as HTMLElement;
          if (target.closest('button')) return;
          const code = target
            .closest(`[${fieldLabelAttribute}]`)
            ?.getAttribute(fieldLabelAttribute);
          if (!code) return;
          if (code === selectedCode) {
            setDeselectedSection(sectionKey);
            // The editor that selected the field lets go of it too.
            const target =
              definition !== undefined &&
              attributeTarget(scanYaml(definition), code);
            if (target) deselectDefinition?.(target);
            return;
          }
          setDeselectedSection(undefined);
          fieldDiagnostics.showInDefinition?.(code)?.();
        }}
        ref={fieldsRef}
        sx={{
          mt: 2,
          p: 2.5,
          ...(revealableLabels && {
            // Pointing at the label colours it as a link, leaving the field
            // as it is.
            [revealableLabels]: {
              cursor: 'pointer',
              '&:hover .MuiTypography-root': { color: 'primary.main' },
            },
          }),
          ...(selectedCode && {
            [`& [data-field-code=${JSON.stringify(selectedCode)}]`]: {
              bgcolor: 'action.selected',
              borderRadius: 1,
              // A tinted margin inside a primary ring, so the field stands out.
              boxShadow: ({ palette, spacing }) =>
                `0 0 0 ${spacing(1)} ${palette.action.selected}, 0 0 0 calc(${spacing(1)} + 2px) ${palette.primary.main}`,
            },
          }),
        }}
        variant="outlined"
      >
        {/* The preview never changes a chosen record, such as its lines. */}
        <RecordWritesContext value={false}>
          <FieldDiagnosticsContext value={fieldDiagnostics}>
            <RevealFieldContext value={revealField}>
              <FieldRevealContext value={revealRequest}>
                {activeViewName === sandboxEditTab && validation.formError && (
                  <Alert severity="error" sx={{ mb: 2 }}>
                    {validation.formError}
                  </Alert>
                )}
                {activeViewName === sandboxEditTab ? (
                  <EditableRecordLayout
                    attributes={attributes}
                    fallbackVisibilityScope="detail"
                    headingAttributes={headingEditableAttributes(
                      editable,
                      views.detail,
                    )}
                    headingLevel="h3"
                    otherAttributes={unplacedEditableAttributes(
                      editable,
                      views.detail,
                    )}
                    contextId={contextId ?? undefined}
                    recordId={previewRecordId}
                    renderEditor={renderEditor}
                    values={values}
                    view={activeView}
                  />
                ) : (
                  activeView && (
                    <RenderedBlueprintView
                      attributes={attributes}
                      contextId={contextId ?? undefined}
                      recordId={previewRecordId}
                      values={values}
                      view={activeView}
                    />
                  )
                )}
              </FieldRevealContext>
            </RevealFieldContext>
          </FieldDiagnosticsContext>
        </RecordWritesContext>
      </Paper>
    </>
  );
};
