import { Paper } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { EmptyState } from '../../components/EmptyState';
import { BlueprintIcon, RecordIcon } from '../../components/systemIcons';
import type { Blueprint } from '../records/api';
import { isExplorerListed } from '../records/explorerListing';
import { ExplorerLoadingIndicator } from './ExplorerLoadingIndicator';
import { ExplorerOverviewSection } from './ExplorerOverviewSection';
import type { OpenRecordPanel } from './ExplorerTableCells';
import type { ExplorerSearch, ExplorerSort } from './search';
import { isRejectedQuery, useExplorerOverview } from './useExplorerOverview';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';

type Props = {
  /** Undefined while the blueprints load. */
  blueprints: Blueprint[] | undefined;
  contextCode: string;
  /** The selected context followed by its ancestors. */
  contextCodes: readonly string[];
  contextId: string | undefined;
  onExplore: (blueprint: string, sort?: ExplorerSort) => void;
  onOpenPanel?: OpenRecordPanel;
  publicationSortAvailable: boolean;
  search: ExplorerSearch;
};

/**
 * One section per blueprint with matching records, shown when none is
 * chosen. Browsing without a query leaves out unlisted blueprints, such as
 * order lines; a query searches them too.
 */
export const ExplorerOverview = ({
  blueprints: allBlueprints,
  contextCode,
  contextCodes,
  contextId,
  onExplore,
  onOpenPanel,
  publicationSortAvailable,
  search,
}: Props) => {
  const { t } = useTranslation();
  const blueprints = search.query?.trim()
    ? allBlueprints
    : allBlueprints?.filter(isExplorerListed);
  const results = useExplorerOverview(blueprints ?? [], {
    contextCode,
    query: search.query ?? '',
  });

  if (!blueprints) return <ExplorerLoadingIndicator />;
  if (blueprints.length === 0)
    return (
      <Paper sx={{ mt: 3 }}>
        <EmptyState icon={BlueprintIcon} title={t('explorer.noBlueprints')} />
      </Paper>
    );

  const sections = blueprints.flatMap((blueprint, index) => {
    const result = results[index];
    const visible = result.isError
      ? !isRejectedQuery(result.error)
      : Boolean(result.data?.items.length);
    return visible ? [{ blueprint, result }] : [];
  });

  if (sections.length === 0) {
    if (results.some((result) => result.isPending))
      return <ExplorerLoadingIndicator />;
    const rejection = results.every((result) => isRejectedQuery(result.error))
      ? results[0]?.error
      : undefined;
    return rejection ? (
      <ApiErrorAlert error={rejection} sx={{ mt: 3 }} />
    ) : (
      <Paper sx={{ mt: 3 }}>
        <EmptyState
          description={
            search.query?.trim()
              ? undefined
              : t('explorer.noRecordsYetOverviewDescription')
          }
          icon={RecordIcon}
          title={t(
            search.query?.trim()
              ? 'explorer.noMatchingRecords'
              : 'explorer.noRecordsYet',
          )}
        />
      </Paper>
    );
  }

  return sections.map(({ blueprint, result }) => (
    <ExplorerOverviewSection
      blueprint={blueprint}
      contextCode={contextCode}
      contextCodes={contextCodes}
      contextId={contextId}
      error={result.error}
      isFetching={result.isFetching}
      key={blueprint.code}
      onExplore={onExplore}
      onOpenPanel={onOpenPanel}
      page={result.data}
      publicationSortAvailable={publicationSortAvailable}
      query={search.query}
    />
  ));
};
