import { CircularProgress } from '@mui/material';
import { Suspense } from 'react';
import { useTranslation } from 'react-i18next';
import { lazyComponent } from '../../components/lazyComponent';
import { loadRecordCommentsPanel } from './loadRecordCommentsPanel';

const RecordCommentsPanel = lazyComponent(
  loadRecordCommentsPanel,
  'RecordCommentsPanel',
);

/** A record's comments, loaded apart from the record page. */
export const LazyRecordCommentsPanel = ({ recordId }: { recordId: string }) => {
  const { t } = useTranslation();
  return (
    <Suspense
      fallback={<CircularProgress aria-label={t('comments.loading')} />}
    >
      <RecordCommentsPanel recordId={recordId} />
    </Suspense>
  );
};
