import { RestrictToVerticalAxis } from '@dnd-kit/abstract/modifiers';
import { move } from '@dnd-kit/helpers';
import { DragDropProvider } from '@dnd-kit/react';
import {
  Autocomplete,
  Box,
  Button,
  Chip,
  Stack,
  TextField,
} from '@mui/material';
import { CodeIcon, PlusIcon } from 'lucide-react';
import { useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ConfirmDialog } from '../../../components/ConfirmDialog';
import { EmptyState } from '../../../components/EmptyState';
import { compactIconSize } from '../../../components/iconSizes';
import { sortablePlugins } from '../../../components/sortableAccessibility';
import { BlueprintIcon } from '../../../components/systemIcons';
import { blueprintKindLabel, blueprintKinds } from '../../blueprints/constants';
import { codePattern } from '../../definition-editor/constants';
import { attributeLabel } from '../../records/recordDisplay';
import {
  addAttribute,
  moveAttribute,
  removeAttribute,
  setBlueprintProperty,
  setDropdownFields,
  setRequired,
} from '../blueprintEdits';
import {
  otherViewNames,
  parseVisualBlueprint,
  type VisualAttribute,
} from '../blueprintModel';
import { codeFromLabel, unusedCode } from '../codes';
import { definitionKeys, fieldKinds, type FieldKind } from '../constants';
import { useLinkTargetOptions } from '../useLinkTargetOptions';
import { AddAttributeDialog } from './AddAttributeDialog';
import { AttributeRow } from './AttributeRow';
import { AttributeSettings } from './AttributeSettings';
import { EditorSection } from './EditorSection';
import { UnreadableDefinitionAlert } from './UnreadableDefinitionAlert';
import { CommitTextField } from './CommitTextField';

const validCode = new RegExp(codePattern);

/** Kinds whose value can name a record in a relationship picker. */
const labelKinds: ReadonlySet<FieldKind> = new Set([
  fieldKinds.text,
  fieldKinds.choice,
  fieldKinds.number,
  fieldKinds.integer,
  fieldKinds.date,
  fieldKinds.datetime,
  fieldKinds.time,
  fieldKinds.status,
  fieldKinds.included,
]);

/** A stable identity for an attribute row, unique even for repeated codes. */
const rowId = (attribute: VisualAttribute, repeated: ReadonlySet<string>) =>
  repeated.has(attribute.code)
    ? `${attribute.code}#${attribute.index}`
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
  takenBlueprintCodes,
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
}) => {
  const { t } = useTranslation();
  const parsed = useMemo(() => parseVisualBlueprint(definition), [definition]);
  const views = useMemo(() => otherViewNames(definition), [definition]);
  const targetOptions = useLinkTargetOptions();
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<VisualAttribute>();
  const [codeTouched, setCodeTouched] = useState(false);
  const blueprint = 'blueprint' in parsed ? parsed.blueprint : undefined;
  const attributes = blueprint?.attributes;
  const repeated = useMemo(() => {
    const seen = new Set<string>();
    const twice = new Set<string>();
    for (const { code } of attributes ?? [])
      (seen.has(code) ? twice : seen).add(code);
    return twice;
  }, [attributes]);
  const ids = useMemo(
    () => (attributes ?? []).map((attribute) => rowId(attribute, repeated)),
    [attributes, repeated],
  );
  const labels = useMemo(
    () =>
      new Map(
        (attributes ?? []).map((attribute) => [
          rowId(attribute, repeated),
          attributeLabel(attribute),
        ]),
      ),
    [attributes, repeated],
  );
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

  if (!blueprint)
    return (
      <UnreadableDefinitionAlert
        error={'error' in parsed ? parsed : { error: 'shape' }}
        onShowYaml={onShowYaml}
        shapeMessage={t('blueprintVisual.unreadable.shape')}
      />
    );

  const saved = new Set(savedAttributeCodes ?? []);
  const isRecord = blueprint.kind === blueprintKinds.record;
  const takenAttributeCodes = new Set(
    blueprint.attributes.map(({ code }) => code),
  );
  const labelOptions = blueprint.attributes
    .filter(({ kind }) => labelKinds.has(kind))
    .map(({ code }) => code);
  const advanced = [
    ...blueprint.advancedSections,
    ...views.map((name) => `${definitionKeys.views}.${name}`),
  ];
  const toggle = (code: string) =>
    onExpandedChange((current) => {
      const next = new Set(current);
      if (next.has(code)) next.delete(code);
      else next.add(code);
      return next;
    });

  const changeName = (name: string) => {
    let next = setBlueprintProperty(definition, definitionKeys.name, name);
    if (creating && !codeTouched && name.trim())
      next = setBlueprintProperty(
        next,
        definitionKeys.code,
        unusedCode(codeFromLabel(name), takenBlueprintCodes ?? new Set()),
      );
    onChange(next);
  };

  return (
    <Stack spacing={2}>
      <EditorSection title={t('blueprintVisual.blueprint.title')}>
        <Stack spacing={2.5}>
          <Stack direction={{ md: 'row', xs: 'column' }} spacing={2}>
            <TextField
              disabled={readOnly}
              helperText={t('blueprintVisual.blueprint.nameHelper')}
              label={t('blueprintVisual.blueprint.name')}
              onChange={(event) => changeName(event.target.value)}
              required
              size="small"
              sx={{ flex: 1 }}
              value={blueprint.name}
            />
            <CommitTextField
              disabled={readOnly || !creating}
              helperText={
                creating
                  ? t('blueprintVisual.blueprint.codeHelper')
                  : t('blueprintVisual.blueprint.codeLocked')
              }
              label={t('blueprintVisual.blueprint.code')}
              onCommit={(code) => {
                setCodeTouched(true);
                onChange(
                  setBlueprintProperty(definition, definitionKeys.code, code),
                );
              }}
              size="small"
              sx={{ flex: 1 }}
              validate={(code) =>
                !validCode.test(code)
                  ? t('definitionEditor.diagnostics.invalidCode')
                  : takenBlueprintCodes?.has(code)
                    ? t('blueprintVisual.blueprint.codeTaken', { code })
                    : undefined
              }
              value={blueprint.code}
            />
          </Stack>
          <TextField
            disabled={readOnly}
            helperText={t('blueprintVisual.blueprint.descriptionHelper')}
            label={t('blueprintVisual.blueprint.description')}
            minRows={2}
            multiline
            onChange={(event) =>
              onChange(
                setBlueprintProperty(
                  definition,
                  definitionKeys.description,
                  event.target.value,
                ),
              )
            }
            size="small"
            value={blueprint.description ?? ''}
          />
          <Box>
            <Chip
              icon={<BlueprintIcon aria-hidden size={compactIconSize} />}
              label={t('blueprintVisual.blueprint.kind', {
                kind: blueprintKindLabel(t, blueprint.kind),
              })}
              size="small"
              variant="outlined"
            />
          </Box>
        </Stack>
      </EditorSection>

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
            modifiers={[RestrictToVerticalAxis]}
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
                const id = ids[attribute.index];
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
                      onChange(moveAttribute(definition, attribute.index, to))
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
                      onChange={(next) => {
                        // A renamed attribute stays open under its new code.
                        const renamed = parseVisualBlueprint(next);
                        const code =
                          'blueprint' in renamed
                            ? renamed.blueprint.attributes[attribute.index]
                                ?.code
                            : undefined;
                        if (code && code !== attribute.code)
                          onExpandedChange(
                            (current) =>
                              new Set(
                                [...current, code].filter(
                                  (item) => item !== attribute.code,
                                ),
                              ),
                          );
                        onChange(next);
                      }}
                      onShowYaml={onShowYaml}
                      saved={saved.has(attribute.code)}
                      tableColumns={blueprint.tableColumns}
                      targetOptions={targetOptions}
                    />
                  </AttributeRow>
                );
              })}
            </Stack>
          </DragDropProvider>
        )}
      </EditorSection>

      {isRecord && (
        <EditorSection
          description={t('blueprintVisual.picker.description')}
          title={t('blueprintVisual.picker.title')}
        >
          <Autocomplete
            disabled={readOnly}
            getOptionLabel={(code) => {
              const attribute = blueprint.attributes.find(
                (item) => item.code === code,
              );
              return attribute ? attributeLabel(attribute) : code;
            }}
            multiple
            onChange={(_, fields) =>
              onChange(setDropdownFields(definition, fields))
            }
            options={labelOptions}
            renderInput={(params) => (
              <TextField
                {...params}
                error={(blueprint.dropdownFields ?? []).length === 0}
                helperText={
                  (blueprint.dropdownFields ?? []).length === 0
                    ? t('blueprintVisual.picker.missing')
                    : undefined
                }
                label={t('blueprintVisual.picker.fields')}
                size="small"
              />
            )}
            value={blueprint.dropdownFields ?? []}
          />
        </EditorSection>
      )}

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

      {adding && (
        <AddAttributeDialog
          canRequire={isRecord && blueprint.recordSchemaReadable}
          onAdd={(attribute) => {
            let next = addAttribute(definition, attribute);
            // A record needs a label in pickers; its first text is a good one.
            if (
              isRecord &&
              (blueprint.dropdownFields ?? []).length === 0 &&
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
          targetOptions={targetOptions}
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
            onChange(removeAttribute(definition, removing.index));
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
