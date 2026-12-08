import { RestrictToVerticalAxis } from '@dnd-kit/abstract/modifiers';
import { move } from '@dnd-kit/helpers';
import { DragDropProvider } from '@dnd-kit/react';
import { Box, Button, Chip, Stack, Tab, Tabs } from '@mui/material';
import { CodeIcon, PlusIcon } from 'lucide-react';
import { useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ConfirmDialog } from '../../../components/ConfirmDialog';
import { EmptyState } from '../../../components/EmptyState';
import { compactIconSize } from '../../../components/iconSizes';
import { sortablePlugins } from '../../../components/sortableAccessibility';
import { useTabAccessibility } from '../../../components/useTabAccessibility';
import { BlueprintIcon } from '../../../components/systemIcons';
import { blueprintKinds } from '../../blueprints/constants';
import { attributeLabel } from '../../records/recordDisplay';
import {
  addAttribute,
  moveAttribute,
  removeAttribute,
  setRequired,
} from '../definitionEdits';
import { setDropdownFields } from '../viewEdits';
import { appendListPath, insertBlock } from '../layoutEdits';
import type { LayoutPath } from '../layoutModel';
import { viewBlockTypes } from '../../views/schemas';
import { blueprintEditorTabs, type BlueprintEditorTab } from '../editorPlace';
import { useMixinLabels } from '../includedAttribute';
import { parseVisualBlueprint, type BlueprintAttribute } from '../visualModel';
import { definitionKeys, fieldKinds, type VisualViewName } from '../constants';
import { AddAttributeDialog } from './AddAttributeDialog';
import { AttributeRow } from './AttributeRow';
import { AttributeSettings } from './AttributeSettings';
import { EditorSection } from './EditorSection';
import { UnreadableDefinitionAlert } from './UnreadableDefinitionAlert';
import { BlueprintPropertiesSection } from './BlueprintPropertiesSection';
import { ViewsTab } from './ViewsTab';

/** Rows are dragged up and down only. */
const verticalOnly = [RestrictToVerticalAxis];

/** A stable identity for an attribute row, unique even for repeated codes. */
const rowId = (attribute: BlueprintAttribute, repeated: ReadonlySet<string>) =>
  repeated.has(attribute.code)
    ? `${attribute.code}#${attribute.location}`
    : attribute.code;

/**
 * Edits a blueprint definition through forms instead of YAML. Every change
 * is a small edit of the YAML text, so comments, formatting and everything
 * the forms do not show stay as they are.
 */
export const BlueprintVisualEditor = ({
  creating,
  definition,
  onChange,
  onShowYaml,
  readOnly,
  expanded,
  onExpandedChange,
  savedAttributeCodes,
  tab,
  takenBlueprintCodes,
  onTabChange,
  onViewChange,
  focusedBlock,
  onFocusBlock,
  view,
}: {
  creating: boolean;
  definition: string;
  onChange: (definition: string) => void;
  onShowYaml: () => void;
  readOnly: boolean;
  /** Codes of the attributes whose settings are shown. */
  expanded: ReadonlySet<string>;
  onExpandedChange: (
    change: (expanded: ReadonlySet<string>) => ReadonlySet<string>,
  ) => void;
  savedAttributeCodes?: readonly string[];
  /** Codes other blueprints use, which a new blueprint cannot take. */
  takenBlueprintCodes?: ReadonlySet<string>;
  /** The tab a record blueprint shows: its attributes or its views. */
  tab: BlueprintEditorTab;
  onTabChange: (tab: BlueprintEditorTab) => void;
  /** The view the Views tab shows. */
  view: VisualViewName;
  onViewChange: (view: VisualViewName) => void;
  /** Shows a block of the record page layout in the preview. */
  /** The block of the record page layout being set up, if any. */
  focusedBlock?: LayoutPath;
  onFocusBlock: (path: LayoutPath | undefined) => void;
}) => {
  const { t } = useTranslation();
  const tabId = useTabAccessibility();
  const parsed = useMixinLabels(
    definition,
    useMemo(() => parseVisualBlueprint(definition), [definition]),
  );
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<BlueprintAttribute>();
  const attributes =
    'blueprint' in parsed ? parsed.blueprint.attributes : undefined;
  // Row ids, unique even for repeated codes, and the labels drag
  // announcements use.
  const { ids, labels } = useMemo(() => {
    const seen = new Set<string>();
    const repeated = new Set<string>();
    for (const { code } of attributes ?? [])
      (seen.has(code) ? repeated : seen).add(code);
    const rows = (attributes ?? []).map(
      (attribute) =>
        [rowId(attribute, repeated), attributeLabel(attribute)] as const,
    );
    return { ids: rows.map(([id]) => id), labels: new Map(rows) };
  }, [attributes]);
  const plugins = useMemo(
    () =>
      sortablePlugins({
        count: ids.length,
        describe: (id) => ({ attribute: labels.get(id) ?? id }),
        messages: {
          cancel: 'blueprintVisual.drag.cancel',
          end: 'blueprintVisual.drag.end',
          instructions: 'blueprintVisual.drag.instructions',
          over: 'blueprintVisual.drag.over',
          start: 'blueprintVisual.drag.start',
        },
        t,
      }),
    [ids.length, labels, t],
  );

  if (!('blueprint' in parsed))
    return (
      <UnreadableDefinitionAlert
        error={parsed}
        onShowYaml={onShowYaml}
        shapeMessage={t('blueprintVisual.unreadable.shape')}
      />
    );

  const { blueprint } = parsed;
  const saved = new Set(savedAttributeCodes ?? []);
  const isRecord = blueprint.kind === blueprintKinds.record;
  const takenAttributeCodes = new Set(
    blueprint.attributes.map(({ code }) => code),
  );
  // A record blueprint's views have their own tab.
  const advanced = [
    ...blueprint.advancedSections,
    ...(isRecord
      ? []
      : blueprint.views.defined.map(
          (name) => `${definitionKeys.views}.${name}`,
        )),
  ];
  const toggle = (code: string) =>
    onExpandedChange((current) => {
      const next = new Set(current);
      if (next.has(code)) next.delete(code);
      else next.add(code);
      return next;
    });

  return (
    <Stack spacing={2}>
      <BlueprintPropertiesSection
        blueprint={blueprint}
        creating={creating}
        definition={definition}
        onChange={onChange}
        readOnly={readOnly}
        takenBlueprintCodes={takenBlueprintCodes}
      />

      {isRecord && (
        <Tabs
          aria-label={t('blueprintVisual.tabs.label')}
          onChange={(_, next: BlueprintEditorTab) => onTabChange(next)}
          value={tab}
        >
          <Tab
            {...tabId.tab(0)}
            label={t('blueprintVisual.tabs.attributes')}
            value={blueprintEditorTabs.attributes}
          />
          <Tab
            {...tabId.tab(1)}
            label={t('blueprintVisual.tabs.views')}
            value={blueprintEditorTabs.views}
          />
        </Tabs>
      )}

      {isRecord && tab === blueprintEditorTabs.views ? (
        <Box {...tabId.panel(1)}>
          <ViewsTab
            blueprint={blueprint}
            definition={definition}
            onChange={onChange}
            focusedBlock={focusedBlock}
            onFocusBlock={onFocusBlock}
            onShowYaml={onShowYaml}
            onViewChange={onViewChange}
            readOnly={readOnly}
            view={view}
          />
        </Box>
      ) : (
        <Stack spacing={2} {...(isRecord ? tabId.panel(0) : {})}>
          <EditorSection
            action={
              <Button
                disabled={readOnly}
                onClick={() => setAdding(true)}
                startIcon={<PlusIcon aria-hidden size={compactIconSize} />}
                variant="contained"
              >
                {t('blueprintVisual.attributes.add')}
              </Button>
            }
            description={t('blueprintVisual.attributes.description')}
            title={t('blueprintVisual.attributes.title', {
              count: blueprint.attributes.length,
            })}
          >
            {blueprint.attributes.length === 0 ? (
              <EmptyState
                description={t('blueprintVisual.attributes.emptyDescription')}
                icon={BlueprintIcon}
                title={t('blueprintVisual.attributes.empty')}
              />
            ) : (
              <DragDropProvider
                modifiers={verticalOnly}
                onDragEnd={(event) => {
                  if (event.canceled) return;
                  const order = move(ids, event);
                  if (order === ids) return;
                  const moved = String(event.operation.source?.id);
                  const from = ids.indexOf(moved);
                  const to = order.indexOf(moved);
                  if (from >= 0 && to >= 0 && from !== to)
                    onChange(moveAttribute(definition, from, to));
                }}
                plugins={plugins}
              >
                <Stack
                  aria-label={t('blueprintVisual.attributes.listLabel')}
                  component="ul"
                  spacing={1}
                  sx={{ m: 0, p: 0 }}
                >
                  {blueprint.attributes.map((attribute) => {
                    const id = ids[attribute.location];
                    return (
                      <AttributeRow
                        attribute={attribute}
                        count={blueprint.attributes.length}
                        disabled={readOnly}
                        expanded={expanded.has(attribute.code)}
                        id={id}
                        isNew={
                          savedAttributeCodes !== undefined &&
                          !saved.has(attribute.code)
                        }
                        key={id}
                        onMove={(to) =>
                          onChange(
                            moveAttribute(definition, attribute.location, to),
                          )
                        }
                        onRemove={() => setRemoving(attribute)}
                        onRequiredChange={(required) =>
                          onChange(
                            setRequired(definition, attribute.code, required),
                          )
                        }
                        onToggle={() => toggle(attribute.code)}
                        requiredEditable={
                          isRecord && blueprint.recordSchemaReadable
                        }
                      >
                        <AttributeSettings
                          attribute={attribute}
                          definition={definition}
                          disabled={readOnly}
                          onChange={onChange}
                          onRename={(code) =>
                            // A renamed attribute stays open under its new code.
                            onExpandedChange(
                              (current) =>
                                new Set(
                                  [...current, code].filter(
                                    (item) => item !== attribute.code,
                                  ),
                                ),
                            )
                          }
                          onShowYaml={onShowYaml}
                          saved={saved.has(attribute.code)}
                        />
                      </AttributeRow>
                    );
                  })}
                </Stack>
              </DragDropProvider>
            )}
          </EditorSection>

          {advanced.length > 0 && (
            <EditorSection
              action={
                <Button
                  onClick={onShowYaml}
                  startIcon={<CodeIcon aria-hidden size={compactIconSize} />}
                  sx={{ flexShrink: 0, whiteSpace: 'nowrap' }}
                >
                  {t('blueprintVisual.editInYaml')}
                </Button>
              }
              description={t('blueprintVisual.advanced.description')}
              title={t('blueprintVisual.advanced.title')}
            >
              <Stack direction="row" sx={{ flexWrap: 'wrap', gap: 1 }}>
                {advanced.map((key) => (
                  <Chip key={key} label={key} size="small" variant="outlined" />
                ))}
              </Stack>
            </EditorSection>
          )}
        </Stack>
      )}

      {adding && (
        <AddAttributeDialog
          canRequire={isRecord && blueprint.recordSchemaReadable}
          onAdd={(attribute) => {
            let next = addAttribute(definition, attribute);
            // A record page layout shows the new attribute too.
            const layout = blueprint.views.detail;
            const appendTo =
              layout && appendListPath(layout.type, layout.groups?.length ?? 0);
            if (appendTo)
              next = insertBlock(next, appendTo, {
                field: attribute.code,
                type:
                  attribute.kind === fieldKinds.link
                    ? viewBlockTypes.relationshipList
                    : viewBlockTypes.field,
              });
            // A record needs a label in pickers; its first text is a good one.
            if (
              isRecord &&
              !blueprint.views.dropdownOption?.fields.length &&
              attribute.kind === fieldKinds.text
            )
              next = setDropdownFields(next, [attribute.code]);
            onChange(next);
            onExpandedChange(
              (current) => new Set([...current, attribute.code]),
            );
            setAdding(false);
          }}
          onClose={() => setAdding(false)}
          takenCodes={takenAttributeCodes}
        />
      )}
      {removing && (
        <ConfirmDialog
          confirmLabel={t('blueprintVisual.removeDialog.confirm')}
          destructive
          error={undefined}
          isPending={false}
          onClose={() => setRemoving(undefined)}
          onConfirm={() => {
            onChange(removeAttribute(definition, removing.location));
            setRemoving(undefined);
          }}
          title={t('blueprintVisual.removeDialog.title', {
            attribute: attributeLabel(removing),
          })}
        >
          {saved.has(removing.code)
            ? t('blueprintVisual.removeDialog.saved')
            : t('blueprintVisual.removeDialog.unsaved')}
        </ConfirmDialog>
      )}
    </Stack>
  );
};
