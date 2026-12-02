import { Box } from '@mui/material';
import { lazy, Suspense } from 'react';
import { useTranslation } from 'react-i18next';
import { minimumYamlEditorHeight } from '../features/blueprints/blueprintEditorUtils';
import { LoadingSpinner } from './LoadingState';
import type { YamlEditorProps } from './YamlEditor';

// Monaco is several megabytes, so the page around the editor opens first.
const YamlEditor = lazy(() =>
  import('./YamlEditor').then(({ YamlEditor }) => ({ default: YamlEditor })),
);

/**
 * `YamlEditor`, loaded on first use. Until Monaco arrives, a spinner holds
 * the editor's place at its size, so the page does not shift when it opens.
 */
export const LazyYamlEditor = (props: YamlEditorProps) => {
  const { t } = useTranslation();
  return (
    <Suspense
      fallback={
        <Box
          sx={{
            alignItems: 'center',
            border: 1,
            borderColor: 'divider',
            display: 'flex',
            height: props.height,
            justifyContent: 'center',
            minHeight: minimumYamlEditorHeight,
            mt: props.marginTop,
          }}
        >
          <LoadingSpinner label={t('common.loadingEditor')} />
        </Box>
      }
    >
      <YamlEditor {...props} />
    </Suspense>
  );
};
