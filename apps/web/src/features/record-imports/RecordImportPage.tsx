import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { ExplorerIcon } from '../../components/systemIcons';
import { QueryErrorNotice } from '../../components/QueryErrorNotice';
import { LoadingSpinner } from '../../components/LoadingState';
import { lexiconText } from '../lexicon/lexicon';
import { blueprintByCodeOptions } from '../records/queryOptions';
import { RecordImportUpload } from './RecordImportUpload';
import { RecordImportDetail } from './RecordImportDetail';

/**
 * Imports one blueprint's records from a CSV file: upload, map columns to
 * attributes, check every row, then import. The import being worked on is
 * in the URL, so a reload or a later visit returns to it.
 */
export const RecordImportPage = ({
  blueprint,
  importId,
  onImportChange,
}: {
  blueprint: string;
  importId: string | undefined;
  onImportChange: (importId: string | undefined) => void;
}) => {
  const { t } = useTranslation();
  const definition = useQuery(blueprintByCodeOptions(blueprint));
  const name = definition.data
    ? lexiconText(definition.data.blueprint.name)
    : blueprint;
  return (
    <PageContainer>
      <PageHeader
        blueprint={{
          code: blueprint,
          name,
          color: definition.data?.blueprint.color,
        }}
        description={t('recordImports.description')}
        icon={ExplorerIcon}
        title={t('recordImports.title', { blueprint: name })}
      />
      <QueryErrorNotice
        error={definition.error}
        isRetrying={definition.isRefetching}
        onRetry={() => void definition.refetch()}
      />
      {definition.isPending && (
        <LoadingSpinner label={t('recordImports.loading')} />
      )}
      {definition.data &&
        (importId ? (
          <RecordImportDetail
            blueprint={blueprint}
            importId={importId}
            onImportChange={onImportChange}
          />
        ) : (
          <RecordImportUpload
            blueprint={blueprint}
            onImportChange={onImportChange}
          />
        ))}
    </PageContainer>
  );
};
