import {
  Alert,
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
import i18n from '../../../i18n';
import { IconLabel } from '../../../components/IconLabel';
import { compactIconSize } from '../../../components/iconSizes';
import { lexiconText } from '../../lexicon/lexicon';
import { principalKinds } from '../../principals/constants';
import { ColorSelect } from './ColorSelect';
import { StatusOptionChip } from '../../records/components/StatusOptionChip';
import { attributeCardinalities } from '../../records/constants';
import {
  changeAttribute,
  attributeCodeProblem,
  changeAttributeCode,
  setAttributeKind,
  type AttributeChange,
} from '../definitionEdits';
import type { VisualAttribute } from '../visualModel';
import { attributeDialect } from '../attributeDialects';
import {
  defaultableFieldKinds,
  fieldKinds,
  fileKindSettings,
  isFileFieldKind,
  textFormats,
  type FieldKind,
  type PickableFieldKind,
  type TextFormat,
} from '../constants';
import {
  fieldKindIcons,
  fieldKindLabelKey,
} from '../../records/fieldKindIcons';
import { IncludedAttributeSummary } from './IncludedAttributeSummary';
import { unusedCode } from '../../definition-editor/unusedCode';
import { codeFromLabel, newChoiceOption } from '../codes';
import { ChoiceOptionsEditor } from './ChoiceOptionsEditor';
import { CommitTextField } from './CommitTextField';
import { TargetBlueprintsField } from './TargetBlueprintsField';

const noCodes: ReadonlySet<string> = new Set();

/** Kinds with a number range, whose default value is a number too. */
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

/** Why `text` is not a number of the kind asked for, if it is not. */
const numberProblem = (text: string, integer: boolean) =>
  parseNumber(text, integer) === undefined
    ? i18n.t(
        integer
          ? 'blueprintVisual.settings.invalidInteger'
          : 'blueprintVisual.settings.invalidNumber',
      )
    : undefined;

/** Select props for a select whose empty option shows its text. */
const emptyOptionSelect = {
  inputLabel: { shrink: true },
  select: { displayEmpty: true },
};

const CheckboxSetting = ({
  checked,
  disabled,
  label,
  onChange,
}: {
  checked: boolean;
  disabled: boolean;
  label: string;
  onChange: (checked: boolean) => void;
}) => (
  <FormControlLabel
    control={
      <Checkbox
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.target.checked)}
      />
    }
    label={label}
  />
);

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
  onRename,
  onShowYaml,
  saved,
  takenCodes = noCodes,
}: {
  attribute: VisualAttribute;
  definition: string;
  disabled: boolean;
  onChange: (definition: string) => void;
  /** Called after the code changes, with the new code. */
  onRename?: (code: string) => void;
  onShowYaml: () => void;
  /** Whether the revision being revised has it, so records store it. */
  saved: boolean;
  /** For a reusable attribute: the codes other reusable attributes use. */
  takenCodes?: ReadonlySet<string>;
}) => {
  const { t } = useTranslation();
  const { kind, location } = attribute;
  const dialect = attributeDialect(location);
  const [codeTouched, setCodeTouched] = useState(false);
  // A mixin's attribute cannot be changed here, only read.
  if (kind === fieldKinds.included)
    return (
      <IncludedAttributeSummary attribute={attribute} definition={definition} />
    );
  const pickableKind = dialect.kinds.find((option) => option === kind);
  const change = (patch: AttributeChange) =>
    onChange(changeAttribute(definition, location, patch));
  const changeCode = (code: string) => {
    setCodeTouched(true);
    const changed = changeAttributeCode(definition, location, code);
    if (changed === undefined) return;
    onChange(changed);
    onRename?.(code);
  };
  const changeLabel = (name: string) =>
    change(
      dialect.codeFollowsLabel && !saved && !codeTouched
        ? { code: unusedCode(codeFromLabel(name), takenCodes), name }
        : { name },
    );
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
      validate={(text) => numberProblem(text, integer)}
      value={numberText(attribute[key])}
    />
  );

  return (
    <Stack spacing={2.5} sx={{ pt: 1 }}>
      <Stack direction={{ md: 'row', xs: 'column' }} spacing={2}>
        <TextField
          disabled={disabled}
          helperText={t('blueprintVisual.settings.labelHelper')}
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
              : t(dialect.codeHelperKey)
          }
          label={t('blueprintVisual.settings.code')}
          onCommit={changeCode}
          size="small"
          sx={{ flex: 1 }}
          validate={(code) =>
            attributeCodeProblem(definition, location, code, takenCodes)
          }
          value={attribute.code}
        />
      </Stack>
      {dialect.description && (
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
            // Between file kinds only the presets' settings change, so
            // other upload settings, such as allowed extensions, stay.
            if (isFileFieldKind(kind) && isFileFieldKind(next)) {
              change({ files: fileKindSettings[next] });
              return;
            }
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
          {dialect.kinds.map((option) => (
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
          helperText={t('blueprintVisual.settings.kindInYaml')}
          label={t('blueprintVisual.settings.kind')}
          size="small"
          sx={{ maxWidth: 360 }}
          value={t(fieldKindLabelKey(kind))}
        />
      )}

      {kind === fieldKinds.text && (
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
            slotProps={emptyOptionSelect}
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
          <TargetBlueprintsField
            disabled={disabled}
            multiple={Boolean(dialect.targetsKey)}
            onChange={(targets) => change({ targets })}
            size="small"
            sx={{ flex: 2 }}
            value={attribute.targets}
          />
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
      {attribute.files && (
        <FormGroup row>
          <FormControlLabel
            control={
              <Checkbox
                checked={attribute.files.many}
                disabled={disabled}
                onChange={(event) =>
                  change({ files: { many: event.target.checked } })
                }
              />
            }
            label={t('blueprintVisual.settings.severalFiles')}
          />
          <FormControlLabel
            control={
              <Checkbox
                checked={attribute.files.imageOnly}
                disabled={disabled}
                onChange={(event) =>
                  change({ files: { imageOnly: event.target.checked } })
                }
              />
            }
            label={t('blueprintVisual.settings.imagesOnly')}
          />
        </FormGroup>
      )}
      {kind === fieldKinds.status && attribute.statusOptions && (
        <Box>
          <Typography component="h4" variant="subtitle2">
            {t('blueprintVisual.settings.statusOptions')}
          </Typography>
          <Stack spacing={1} sx={{ mt: 1 }}>
            {attribute.statusOptions.map(({ code, label, color }) => {
              const name = label ? lexiconText(label) : code;
              return (
                <Stack
                  key={code}
                  direction="row"
                  sx={{
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 1,
                  }}
                >
                  <StatusOptionChip label={name} color={color} />
                  <ColorSelect
                    disabled={disabled}
                    option={name}
                    value={color}
                    onChange={(color) =>
                      change({ statusColor: { code, color } })
                    }
                  />
                </Stack>
              );
            })}
          </Stack>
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
        <CheckboxSetting
          checked={attribute.readonly}
          disabled={disabled}
          label={t('blueprintVisual.settings.readonly')}
          onChange={(readonly) => change({ readonly })}
        />
        {dialect.searchSettings && (
          <>
            <CheckboxSetting
              checked={attribute.searchable}
              disabled={disabled}
              label={t('blueprintVisual.settings.searchable')}
              onChange={(searchable) =>
                change(
                  searchable
                    ? { searchable }
                    : { facetable: false, searchable: false },
                )
              }
            />
            <CheckboxSetting
              checked={attribute.facetable}
              disabled={disabled || !attribute.searchable}
              label={t('blueprintVisual.settings.facetable')}
              onChange={(facetable) => change({ facetable })}
            />
          </>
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
        slotProps={emptyOptionSelect}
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
        slotProps={emptyOptionSelect}
        value={typeof value === 'string' ? value : ''}
      >
        <MenuItem value="">{t('blueprintVisual.settings.noDefault')}</MenuItem>
        {(attribute.choices ?? []).map(
          ({ code, label: optionLabel, color }) => (
            <MenuItem key={code} value={code}>
              {color ? (
                <StatusOptionChip
                  label={optionLabel ? lexiconText(optionLabel) : code}
                  color={color}
                />
              ) : optionLabel ? (
                lexiconText(optionLabel)
              ) : (
                code
              )}
            </MenuItem>
          ),
        )}
      </TextField>
    );
  const numeric = rangeKinds.has(attribute.kind);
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
      validate={(text) => (numeric ? numberProblem(text, integer) : undefined)}
      value={value === undefined ? '' : String(value)}
    />
  );
};
