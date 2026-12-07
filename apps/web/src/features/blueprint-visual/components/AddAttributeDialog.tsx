import {
  Autocomplete,
  Checkbox,
  FormControlLabel,
  ListItemText,
  MenuItem,
  Stack,
  TextField,
} from '@mui/material';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { FormDialog } from '../../../components/FormDialog';
import { IconLabel } from '../../../components/IconLabel';
import { codePattern } from '../../definition-editor/constants';
import { lexiconText } from '../../lexicon/lexicon';
import type { KindSettings } from '../blueprintEdits';
import { codeFromLabel, newChoiceOption, unusedCode } from '../codes';
import {
  fieldKinds,
  pickableFieldKinds,
  type PickableFieldKind,
} from '../constants';
import { fieldKindIcons, fieldKindLabelKey } from '../fieldKindIcons';
import type { TargetOption } from './AttributeSettings';

const validCode = new RegExp(codePattern);

export type NewAttribute = {
  code: string;
  kind: PickableFieldKind;
  name: string;
  required: boolean;
  settings: KindSettings;
};

/**
 * Asks for what a new attribute needs: a label, what it holds and whether
 * it is required. Its code follows the label until edited.
 */
export const AddAttributeDialog = ({
  canRequire,
  onAdd,
  onClose,
  takenCodes,
  targetOptions,
}: {
  /** Whether the blueprint can require values, as record blueprints can. */
  canRequire: boolean;
  onAdd: (attribute: NewAttribute) => void;
  onClose: () => void;
  takenCodes: ReadonlySet<string>;
  targetOptions: readonly TargetOption[];
}) => {
  const { t } = useTranslation();
  const [name, setName] = useState('');
  const [editedCode, setEditedCode] = useState<string>();
  const [kind, setKind] = useState<PickableFieldKind>(fieldKinds.text);
  const [required, setRequired] = useState(false);
  const [targets, setTargets] = useState<string[]>([]);
  const [submitted, setSubmitted] = useState(false);
  const code =
    editedCode ??
    (name.trim() ? unusedCode(codeFromLabel(name), takenCodes) : '');
  const codeProblem = !code
    ? t('blueprintVisual.addDialog.codeMissing')
    : !validCode.test(code)
      ? t('definitionEditor.diagnostics.invalidCode')
      : takenCodes.has(code)
        ? t('definitionEditor.diagnostics.nameTaken', { name: code })
        : undefined;
  const nameProblem = name.trim()
    ? undefined
    : t('blueprintVisual.addDialog.labelMissing');

  return (
    <FormDialog
      isPending={false}
      onClose={onClose}
      onSubmit={() => {
        setSubmitted(true);
        if (codeProblem || nameProblem) return;
        onAdd({
          code,
          kind,
          name: name.trim(),
          required,
          settings: {
            choices: [
              newChoiceOption(t('blueprintVisual.choices.firstOption'), []),
            ],
            targets,
          },
        });
      }}
      submitLabel={t('blueprintVisual.addDialog.submit')}
      title={t('blueprintVisual.addDialog.title')}
    >
      <Stack spacing={2.5} sx={{ pt: 1 }}>
        <TextField
          error={submitted && Boolean(nameProblem)}
          helperText={
            (submitted && nameProblem) ||
            t('blueprintVisual.addDialog.labelHelper')
          }
          label={t('blueprintVisual.settings.label')}
          onChange={(event) => setName(event.target.value)}
          required
          value={name}
        />
        <TextField
          label={t('blueprintVisual.settings.kind')}
          onChange={(event) => setKind(event.target.value as PickableFieldKind)}
          select
          slotProps={{
            select: {
              renderValue: (value) => (
                <IconLabel icon={fieldKindIcons[value as PickableFieldKind]}>
                  {t(fieldKindLabelKey(value as PickableFieldKind))}
                </IconLabel>
              ),
            },
          }}
          value={kind}
        >
          {pickableFieldKinds.map((option) => (
            <MenuItem key={option} value={option}>
              <IconLabel icon={fieldKindIcons[option]}>
                <ListItemText
                  primary={t(fieldKindLabelKey(option))}
                  secondary={t(`blueprintVisual.kindHints.${option}`)}
                />
              </IconLabel>
            </MenuItem>
          ))}
        </TextField>
        {kind === fieldKinds.link && (
          <Autocomplete
            getOptionLabel={(option) => {
              const target = targetOptions.find((item) => item.code === option);
              return target
                ? `${lexiconText(target.name)} (${option})`
                : option;
            }}
            multiple
            onChange={(_, value) => setTargets(value)}
            options={targetOptions.map(({ code: option }) => option)}
            renderInput={(params) => (
              <TextField
                {...params}
                helperText={t('blueprintVisual.settings.targetsHelper')}
                label={t('blueprintVisual.settings.targets')}
              />
            )}
            value={targets}
          />
        )}
        <TextField
          error={
            (submitted || editedCode !== undefined) && Boolean(codeProblem)
          }
          helperText={
            ((submitted || editedCode !== undefined) && codeProblem) ||
            t('blueprintVisual.addDialog.codeHelper')
          }
          label={t('blueprintVisual.settings.code')}
          onChange={(event) => setEditedCode(event.target.value)}
          value={code}
        />
        {canRequire && (
          <FormControlLabel
            control={
              <Checkbox
                checked={required}
                onChange={(event) => setRequired(event.target.checked)}
              />
            }
            label={t('blueprintVisual.addDialog.required')}
          />
        )}
      </Stack>
    </FormDialog>
  );
};
