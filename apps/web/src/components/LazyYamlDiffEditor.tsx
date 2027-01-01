import { Suspense, type ComponentProps } from 'react';
import { useTranslation } from 'react-i18next';
import { lazyComponent } from './lazyComponent';
import { LoadingState } from './LoadingState';

// Monaco is several megabytes, so the page around the comparison opens first.
const YamlDiffEditor = lazyComponent(
  () => import('./YamlDiffEditor'),
  'YamlDiffEditor',
);

/** `YamlDiffEditor`, loaded on first use. */
export const LazyYamlDiffEditor = (
  props: ComponentProps<typeof YamlDiffEditor>,
) => {
  const { t } = useTranslation();
  return (
    <Suspense
      fallback={<LoadingState>{t('common.loadingComparison')}</LoadingState>}
    >
      <YamlDiffEditor {...props} />
    </Suspense>
  );
};
