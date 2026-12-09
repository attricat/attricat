import { Alert, Box, Button } from '@mui/material';
import { useTranslation } from 'react-i18next';
import type { Attribute } from '../api';
import { conflictResolutions, type ConflictResolution } from '../constants';
import { ConflictingChange } from './ConflictingChange';

/**
 * The record was saved elsewhere while changes here were pending, setting
 * some of the same fields: lists each one's two values and lets the user keep
 * theirs or take the latest.
 */
export const SaveConflictAlert = ({
  attributes,
  disabled = false,
  latest,
  onResolve,
  pending,
}: {
  /** The fields whose pending change clashes with the latest value. */
  attributes: readonly Attribute[];
  /** Whether a choice is already being applied. */
  disabled?: boolean;
  latest: Readonly<Record<string, string>>;
  onResolve: (resolution: ConflictResolution) => void;
  pending: Readonly<Record<string, string>>;
}) => {
  const { t } = useTranslation();
  return (
    <Alert
      action={
        <Box sx={{ display: 'flex', gap: 1 }}>
          <Button
            color="inherit"
            disabled={disabled}
            onClick={() => onResolve(conflictResolutions.keepMine)}
            size="small"
          >
            {t('records.keepMyChanges')}
          </Button>
          <Button
            color="inherit"
            disabled={disabled}
            onClick={() => onResolve(conflictResolutions.useTheirs)}
            size="small"
          >
            {t('records.useLatestValues')}
          </Button>
        </Box>
      }
      severity="warning"
      sx={{ mb: 2 }}
    >
      {t('records.changedWhileEditing')}
      <Box component="ul" sx={{ mb: 0, mt: 1, pl: 2 }}>
        {attributes.map((attribute) => (
          <li key={attribute.code}>
            <ConflictingChange
              attribute={attribute}
              mine={pending[attribute.code] ?? ''}
              theirs={latest[attribute.code] ?? ''}
            />
          </li>
        ))}
      </Box>
    </Alert>
  );
};
