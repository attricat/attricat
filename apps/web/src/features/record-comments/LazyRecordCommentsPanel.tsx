import { CircularProgress } from '@mui/material';
import { lazy, Suspense } from 'react';
import { useTranslation } from 'react-i18next';
import { loadRecordCommentsPanel } from './loadRecordCommentsPanel';

const RecordCommentsPanel = lazy(() =>
  loadRecordCommentsPanel().then((module) => ({
    default: module.RecordCommentsPanel,
  })),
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
