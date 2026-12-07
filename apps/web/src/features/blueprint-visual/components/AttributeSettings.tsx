import {
  Alert,
  Autocomplete,
  Box,
  Button,
  Checkbox,
  FormControlLabel,
  FormGroup,
  FormLabel,
  MenuItem,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import { CodeIcon } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { IconLabel } from '../../../components/IconLabel';
import { compactIconSize } from '../../../components/iconSizes';
import { lexiconText } from '../../lexicon/lexicon';
import { principalKinds } from '../../principals/constants';
import { attributeCardinalities } from '../../records/constants';
import { codePattern } from '../../definition-editor/constants';
import {
  changeAttribute,
  renameAttribute,
  setAttributeKind,
  setStandaloneCode,
  setTableColumn,
  type AttributeChange,
} from '../blueprintEdits';
import type { VisualAttribute } from '../blueprintModel';
import {
  defaultableFieldKinds,
  fieldKinds,
  pickableFieldKinds,
  reusablePickableFieldKinds,
  standaloneAttribute,
  textFormats,
  type FieldKind,
  type PickableFieldKind,
  type TextFormat,
} from '../constants';
import { fieldKindIcons, fieldKindLabelKey } from '../fieldKindIcons';
import { codeFromLabel, newChoiceOption, unusedCode } from '../codes';
import { ChoiceOptionsEditor } from './ChoiceOptionsEditor';
import { CommitTextField } from './CommitTextField';

/** A blueprint a link field may point to. */
export type TargetOption = { code: string; name: string };

const validCode = new RegExp(codePattern);

/** Searchable and facetable, which only reusable attributes have. */
export type StandaloneSettings = {
  facetable: boolean;
  searchable: boolean;
  /** Codes other reusable attributes use. */
  takenCodes: ReadonlySet<string>;
  /** Whether the code follows the label until the author changes it. */
  codeFollowsLabel: boolean;
};

const lengthKinds: ReadonlySet<FieldKind> = new Set([fieldKinds.text]);
const rangeKinds: ReadonlySet<FieldKind> = new Set([
  fieldKinds.number,
  fieldKinds.integer,
]);

/** Text of an optional number; empty when absent. */
const numberText = (value: number | undefined) =>
  value === undefined ? '' : String(value);
/** The number in `text`, `null` for empty text, `undefined` when invalid. */
const parseNumber = (text: string, integer: boolean) => {
  if (!text.trim()) return null;
  const value = Number(text);
  if (!Number.isFinite(value) || (integer && !Number.isInteger(value)))
    return undefined;
  return value;
};

const inputTypes: Partial<Record<FieldKind, string>> = {
  [fieldKinds.date]: 'date',
  [fieldKinds.time]: 'time',
};

/**
 * Everything the visual editor can set on one attribute, by its kind, and
 * a pointer to YAML for what it cannot.
 */
export const AttributeSettings = ({
  attribute,
  definition,
  disabled,
  onChange,
  onShowYaml,
  saved,
  standalone,
  tableColumns,
  targetOptions,
}: {
  attribute: VisualAttribute;
  definition: string;
  disabled: boolean;
  onChange: (definition: string) => void;
  onShowYaml: () => void;
  /** Whether the revision being revised has it, so records store it. */
  saved: boolean;
  /** Given for a reusable attribute, the whole definition. */
  standalone?: StandaloneSettings;
  tableColumns?: readonly string[];
  targetOptions: readonly TargetOption[];
}) => {
  const { t } = useTranslation();
  const { kind } = attribute;
  const location = standalone ? standaloneAttribute : attribute.index;
  const kindOptions: readonly PickableFieldKind[] = standalone
    ? reusablePickableFieldKinds
    : pickableFieldKinds;
  const pickableKind = kindOptions.find((option) => option === kind);
  const [codeTouched, setCodeTouched] = useState(false);
  const change = (patch: AttributeChange) =>
    onChange(changeAttribute(definition, location, patch));
  const codeProblem = (code: string) => {
    if (!standalone) {
      const renamed = renameAttribute(definition, attribute.index, code);
      return 'problem' in renamed ? renamed.problem : undefined;
    }
    if (!validCode.test(code))
      return t('definitionEditor.diagnostics.invalidCode');
    if (standalone.takenCodes.has(code))
      return t('blueprintVisual.settings.reusableCodeTaken', { code });
    return undefined;
  };
  const changeCode = (code: string) => {
    setCodeTouched(true);
    if (standalone) onChange(setStandaloneCode(definition, code));
    else {
      const renamed = renameAttribute(definition, attribute.index, code);
      if ('definition' in renamed) onChange(renamed.definition);
    }
  };
  const changeLabel = (name: string) => {
    const labelled = changeAttribute(definition, location, { name });
    onChange(
      standalone?.codeFollowsLabel && !codeTouched
        ? setStandaloneCode(
            labelled,
            unusedCode(codeFromLabel(name), standalone.takenCodes),
          )
        : labelled,
    );
  };
  const targetCodes = targetOptions.map(({ code }) => code);
  const targetLabel = (code: string) => {
    const target = targetOptions.find((item) => item.code === code);
    return target ? `${lexiconText(target.name)} (${code})` : code;
  };
  const numberField = (
    key: 'minLength' | 'maxLength' | 'minimum' | 'maximum',
    integer: boolean,
  ) => (
    <CommitTextField
      disabled={disabled}
      label={t(`blueprintVisual.settings.${key}`)}
      onCommit={(text) => {
        const value = parseNumber(text, integer);
        if (value !== undefined) change({ [key]: value });
      }}
      size="small"
      slotProps={{ htmlInput: { inputMode: 'decimal' } }}
      validate={(text) =>
        parseNumber(text, integer) === undefined
          ? t(
              integer
                ? 'blueprintVisual.settings.invalidInteger'
                : 'blueprintVisual.settings.invalidNumber',
            )
          : undefined
      }
      value={numberText(attribute[key])}
    />
  );

  return (
    <Stack spacing={2.5} sx={{ pt: 1 }}>
      <Stack direction={{ md: 'row', xs: 'column' }} spacing={2}>
        <TextField
          disabled={disabled || kind === fieldKinds.included}
          helperText={
            kind === fieldKinds.included
              ? t('blueprintVisual.settings.labelFromMixin')
              : t('blueprintVisual.settings.labelHelper')
          }
          label={t('blueprintVisual.settings.label')}
          onChange={(event) => changeLabel(event.target.value)}
          placeholder={attribute.code.replaceAll('_', ' ')}
          size="small"
          sx={{ flex: 1 }}
          value={attribute.name ?? ''}
        />
        <CommitTextField
          disabled={disabled || saved}
          helperText={
            saved
              ? t('blueprintVisual.settings.codeLocked')
              : standalone
                ? t('blueprintVisual.settings.reusableCodeHelper')
                : t('blueprintVisual.settings.codeHelper')
          }
          label={t('blueprintVisual.settings.code')}
          onCommit={changeCode}
          size="small"
          sx={{ flex: 1 }}
          validate={codeProblem}
          value={attribute.code}
        />
      </Stack>
      {kind !== fieldKinds.included && !standalone && (
        <TextField
          disabled={disabled}
          helperText={t('blueprintVisual.settings.descriptionHelper')}
          label={t('blueprintVisual.settings.description')}
          minRows={2}
          multiline
          onChange={(event) => change({ description: event.target.value })}
          size="small"
          value={attribute.description ?? ''}
        />
      )}
      {pickableKind ? (
        <TextField
          disabled={disabled}
          helperText={
            saved ? t('blueprintVisual.settings.kindChangeWarning') : undefined
          }
          label={t('blueprintVisual.settings.kind')}
          onChange={(event) => {
            const next = event.target.value as PickableFieldKind;
            onChange(
              setAttributeKind(definition, location, next, {
                choices: [
                  newChoiceOption(t('blueprintVisual.choices.firstOption'), []),
                ],
              }),
            );
          }}
          select
          size="small"
          sx={{ maxWidth: 360 }}
          value={pickableKind}
        >
          {kindOptions.map((option) => (
            <MenuItem key={option} value={option}>
              <IconLabel icon={fieldKindIcons[option]}>
                {t(fieldKindLabelKey(option))}
              </IconLabel>
            </MenuItem>
          ))}
        </TextField>
      ) : (
        <TextField
          disabled
          helperText={
            kind === fieldKinds.included && attribute.from
              ? t('blueprintVisual.settings.fromMixin', {
                  from: attribute.from,
                })
              : t('blueprintVisual.settings.kindInYaml')
          }
          label={t('blueprintVisual.settings.kind')}
          size="small"
          sx={{ maxWidth: 360 }}
          value={t(fieldKindLabelKey(kind))}
        />
      )}

      {lengthKinds.has(kind) && (
        <Stack direction={{ sm: 'row', xs: 'column' }} spacing={2}>
          {numberField('minLength', true)}
          {numberField('maxLength', true)}
          <TextField
            disabled={disabled}
            label={t('blueprintVisual.settings.format')}
            onChange={(event) =>
              change({
                format: (event.target.value || null) as TextFormat | null,
              })
            }
            select
            size="small"
            slotProps={{
              inputLabel: { shrink: true },
              select: { displayEmpty: true },
            }}
            sx={{ minWidth: 200 }}
            value={attribute.format ?? ''}
          >
            <MenuItem value="">
              {t('blueprintVisual.settings.formatNone')}
            </MenuItem>
            <MenuItem value={textFormats.email}>
              {t('blueprintVisual.settings.formatEmail')}
            </MenuItem>
            <MenuItem value={textFormats.uri}>
              {t('blueprintVisual.settings.formatUri')}
            </MenuItem>
          </TextField>
        </Stack>
      )}
      {rangeKinds.has(kind) && (
        <Stack direction={{ sm: 'row', xs: 'column' }} spacing={2}>
          {numberField('minimum', kind === fieldKinds.integer)}
          {numberField('maximum', kind === fieldKinds.integer)}
        </Stack>
      )}
      {kind === fieldKinds.choice && attribute.choices && (
        <ChoiceOptionsEditor
          codesFollowLabels={!saved}
          disabled={disabled}
          onChange={(choices) => change({ choices })}
          options={attribute.choices}
        />
      )}
      {kind === fieldKinds.link && (
        <Stack direction={{ md: 'row', xs: 'column' }} spacing={2}>
          {standalone ? (
            <Autocomplete
              disabled={disabled}
              getOptionLabel={targetLabel}
              onChange={(_, target) =>
                change({ targets: target ? [target] : [] })
              }
              options={targetCodes}
              renderInput={(params) => (
                <TextField
                  {...params}
                  helperText={t('blueprintVisual.settings.targetsHelper')}
                  label={t('blueprintVisual.settings.targets')}
                  size="small"
                />
              )}
              sx={{ flex: 2 }}
              value={attribute.targets[0] ?? null}
            />
          ) : (
            <Autocomplete
              disabled={disabled}
              getOptionLabel={targetLabel}
              multiple
              onChange={(_, targets) => change({ targets })}
              options={targetCodes}
              renderInput={(params) => (
                <TextField
                  {...params}
                  helperText={t('blueprintVisual.settings.targetsHelper')}
                  label={t('blueprintVisual.settings.targets')}
                  size="small"
                />
              )}
              sx={{ flex: 2 }}
              value={attribute.targets}
            />
          )}
          <TextField
            disabled={disabled}
            label={t('blueprintVisual.settings.cardinality')}
            onChange={(event) => change({ cardinality: event.target.value })}
            select
            size="small"
            sx={{ flex: 1 }}
            value={attribute.cardinality ?? attributeCardinalities.many}
          >
            <MenuItem value={attributeCardinalities.one}>
              {t('blueprintVisual.settings.cardinalityOne')}
            </MenuItem>
            <MenuItem value={attributeCardinalities.many}>
              {t('blueprintVisual.settings.cardinalityMany')}
            </MenuItem>
          </TextField>
        </Stack>
      )}
      {kind === fieldKinds.person && (
        <Box>
          <FormLabel component="legend">
            {t('blueprintVisual.settings.principalKinds')}
          </FormLabel>
          <FormGroup row>
            {Object.values(principalKinds).map((principalKind) => {
              const kinds = attribute.principalKinds ?? [];
              const checked = kinds.includes(principalKind);
              return (
                <FormControlLabel
                  control={
                    <Checkbox
                      checked={checked}
                      disabled={disabled || (checked && kinds.length === 1)}
                      onChange={() =>
                        change({
                          principalKinds: checked
                            ? kinds.filter((item) => item !== principalKind)
                            : Object.values(principalKinds).filter(
                                (item) =>
                                  item === principalKind ||
                                  kinds.includes(item),
                              ),
                        })
                      }
                    />
                  }
                  key={principalKind}
                  label={t(`blueprintVisual.settings.${principalKind}s`)}
                />
              );
            })}
          </FormGroup>
        </Box>
      )}
      {kind === fieldKinds.status && attribute.statusOptions && (
        <Box>
          <Typography component="h4" variant="subtitle2">
            {t('blueprintVisual.settings.statusOptions')}
          </Typography>
          <Typography variant="body2">
            {attribute.statusOptions
              .map(({ code, label }) => (label ? lexiconText(label) : code))
              .join(' · ')}
          </Typography>
        </Box>
      )}

      {defaultableFieldKinds.has(kind) && (
        <DefaultValueField
          attribute={attribute}
          disabled={disabled}
          onChange={(defaultValue) => change({ defaultValue })}
        />
      )}
      <Stack direction="row" sx={{ columnGap: 3, flexWrap: 'wrap' }}>
        <FormControlLabel
          control={
            <Checkbox
              checked={attribute.readonly}
              disabled={disabled}
              onChange={(event) => change({ readonly: event.target.checked })}
            />
          }
          label={t('blueprintVisual.settings.readonly')}
        />
        {standalone && (
          <>
            <FormControlLabel
              control={
                <Checkbox
                  checked={standalone.searchable}
                  disabled={disabled}
                  onChange={(event) =>
                    change(
                      event.target.checked
                        ? { searchable: true }
                        : { facetable: false, searchable: false },
                    )
                  }
                />
              }
              label={t('blueprintVisual.settings.searchable')}
            />
            <FormControlLabel
              control={
                <Checkbox
                  checked={standalone.facetable}
                  disabled={disabled || !standalone.searchable}
                  onChange={(event) =>
                    change({ facetable: event.target.checked })
                  }
                />
              }
              label={t('blueprintVisual.settings.facetable')}
            />
          </>
        )}
        {tableColumns && (
          <FormControlLabel
            control={
              <Checkbox
                checked={tableColumns.includes(attribute.code)}
                disabled={disabled}
                onChange={(event) =>
                  onChange(
                    setTableColumn(
                      definition,
                      attribute.code,
                      event.target.checked,
                    ),
                  )
                }
              />
            }
            label={t('blueprintVisual.settings.showInTable')}
          />
        )}
      </Stack>
      {(attribute.advancedKeys.length > 0 ||
        attribute.customValidation ||
        kind === fieldKinds.status) && (
        <Alert
          action={
            <Button
              color="inherit"
              onClick={onShowYaml}
              size="small"
              startIcon={<CodeIcon aria-hidden size={compactIconSize} />}
              sx={{ whiteSpace: 'nowrap' }}
            >
              {t('blueprintVisual.editInYaml')}
            </Button>
          }
          severity="info"
        >
          {[
            attribute.advancedKeys.length > 0 &&
              t('blueprintVisual.settings.advancedKeys', {
                keys: attribute.advancedKeys.join(', '),
              }),
            attribute.customValidation &&
              t('blueprintVisual.settings.customValidation'),
            kind === fieldKinds.status &&
              t('blueprintVisual.settings.statusInYaml'),
          ]
            .filter(Boolean)
            .join(' ')}
        </Alert>
      )}
    </Stack>
  );
};

/** The value a new record starts with, in the input its kind needs. */
const DefaultValueField = ({
  attribute,
  disabled,
  onChange,
}: {
  attribute: VisualAttribute;
  disabled: boolean;
  onChange: (value: string | number | boolean | null) => void;
}) => {
  const { t } = useTranslation();
  const label = t('blueprintVisual.settings.defaultValue');
  const value = attribute.defaultValue;
  const common = {
    disabled,
    label,
    size: 'small',
    sx: { maxWidth: 360 },
  } as const;
  if (attribute.kind === fieldKinds.boolean)
    return (
      <TextField
        {...common}
        onChange={(event) =>
          onChange(
            event.target.value === '' ? null : event.target.value === 'true',
          )
        }
        select
        slotProps={{
          inputLabel: { shrink: true },
          select: { displayEmpty: true },
        }}
        value={value === undefined ? '' : String(value)}
      >
        <MenuItem value="">{t('blueprintVisual.settings.noDefault')}</MenuItem>
        <MenuItem value="true">{t('blueprintVisual.settings.yes')}</MenuItem>
        <MenuItem value="false">{t('blueprintVisual.settings.no')}</MenuItem>
      </TextField>
    );
  if (attribute.kind === fieldKinds.choice)
    return (
      <TextField
        {...common}
        onChange={(event) => onChange(event.target.value || null)}
        select
        slotProps={{
          inputLabel: { shrink: true },
          select: { displayEmpty: true },
        }}
        value={typeof value === 'string' ? value : ''}
      >
        <MenuItem value="">{t('blueprintVisual.settings.noDefault')}</MenuItem>
        {(attribute.choices ?? []).map(({ code, label: optionLabel }) => (
          <MenuItem key={code} value={code}>
            {optionLabel ? lexiconText(optionLabel) : code}
          </MenuItem>
        ))}
      </TextField>
    );
  const numeric =
    attribute.kind === fieldKinds.number ||
    attribute.kind === fieldKinds.integer;
  const integer = attribute.kind === fieldKinds.integer;
  return (
    <CommitTextField
      {...common}
      helperText={
        attribute.kind === fieldKinds.datetime
          ? t('blueprintVisual.settings.datetimeHelper')
          : undefined
      }
      onCommit={(text) => {
        if (!numeric) {
          onChange(text || null);
          return;
        }
        const parsed = parseNumber(text, integer);
        if (parsed !== undefined) onChange(parsed);
      }}
      slotProps={{
        inputLabel: { shrink: true },
        htmlInput: numeric ? { inputMode: 'decimal' } : undefined,
      }}
      type={inputTypes[attribute.kind]}
      validate={(text) =>
        numeric && parseNumber(text, integer) === undefined
          ? t(
              integer
                ? 'blueprintVisual.settings.invalidInteger'
                : 'blueprintVisual.settings.invalidNumber',
            )
          : undefined
      }
      value={value === undefined ? '' : String(value)}
    />
  );
};
