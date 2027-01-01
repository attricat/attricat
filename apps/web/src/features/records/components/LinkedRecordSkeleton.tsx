import { Skeleton, Stack } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { VIEW_LAYOUT_SPACING } from '../../views/constants';
import { fieldSkeletons } from '../constants';

/** Holds the place of a linked record's fields, each a label above a value. */
export const LinkedRecordSkeleton = () => {
  const { t } = useTranslation();
  return (
    <Stack
      aria-busy
      aria-label={t('records.loadingRelatedRecord')}
      spacing={VIEW_LAYOUT_SPACING}
    >
      {fieldSkeletons.map((key) => (
        <Stack key={key} spacing={0.5}>
          <Skeleton variant="text" width="30%" />
          <Skeleton variant="text" width="60%" />
        </Stack>
      ))}
    </Stack>
  );
};
