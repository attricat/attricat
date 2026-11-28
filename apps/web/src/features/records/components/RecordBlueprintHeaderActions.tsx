import { Box, Chip } from '@mui/material';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { RecordSchemaStatus } from './RecordSchemaStatus';

type Props = {
  /** Shows whether the record matches the blueprint's current schema. */
  schemaOutdated?: boolean;
  children?: ReactNode;
  isSample?: boolean;
  /** Record controls placed last in the row, such as the actions menu. */
  trailing?: ReactNode;
};

/**
 * Page header actions: the record's status chips, its sample state and
 * schema status, then its controls. The Actions menu leads to the blueprint.
 */
export const RecordBlueprintHeaderActions = ({
  children,
  isSample = false,
  schemaOutdated,
  trailing,
}: Props) => {
  const { t } = useTranslation();
  return (
    <Box
      sx={{ alignItems: 'center', display: 'flex', flexWrap: 'wrap', gap: 1 }}
    >
      {children}
      {isSample && (
        <Chip color="info" label={t('records.sample')} size="small" />
      )}
      {schemaOutdated !== undefined && (
        <RecordSchemaStatus schemaOutdated={schemaOutdated} />
      )}
      {trailing}
    </Box>
  );
};
