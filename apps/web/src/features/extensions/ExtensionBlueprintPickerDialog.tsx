import { Alert, MenuItem, Stack, TextField } from '@mui/material';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { lexiconText } from '../lexicon/lexicon';
import type { BlueprintPick, BlueprintPickerRequest } from './pickerStore';
import { useReadableBlueprints } from './readableBlueprints';

/**
 * The host-drawn dialog in which the person chooses a blueprint. It offers
 * only published blueprints whose records they may read, and answers with
 * the chosen one's current published revision.
 */
export const ExtensionBlueprintPickerDialog = ({
  onAnswer,
  request,
}: {
  onAnswer: (pick: BlueprintPick | null) => void;
  request: BlueprintPickerRequest;
}) => {
  const { t } = useTranslation();
  const readable = useReadableBlueprints(true);
  const [code, setCode] = useState('');
  const chosen = readable.blueprints.find((item) => item.code === code);
  const noBlueprints = !readable.isPending && readable.blueprints.length === 0;
  return (
    <ConfirmDialog
      confirmDisabled={!chosen}
      confirmLabel={t('extensions.recordPicker.choose')}
      error={null}
      isPending={false}
      maxWidth="sm"
      onClose={() => onAnswer(null)}
      onConfirm={() =>
        chosen &&
        onAnswer({
          id: chosen.id,
          code: chosen.code,
          name: lexiconText(chosen.name),
          version: chosen.version,
        })
      }
      title={request.title ?? t('extensions.blueprintPicker.title')}
    >
      <Stack spacing={2} sx={{ pt: 1 }}>
        {noBlueprints ? (
          <Alert severity="info">
            {t('extensions.recordPicker.noBlueprints')}
          </Alert>
        ) : (
          <TextField
            disabled={readable.isPending}
            fullWidth
            label={t('extensions.recordPicker.blueprint')}
            onChange={(event) => setCode(event.target.value)}
            select
            value={chosen ? code : ''}
          >
            {readable.blueprints.map((item) => (
              <MenuItem key={item.id} value={item.code}>
                {lexiconText(item.name)}
              </MenuItem>
            ))}
          </TextField>
        )}
      </Stack>
    </ConfirmDialog>
  );
};
