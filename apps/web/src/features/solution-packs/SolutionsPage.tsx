import { Box, Chip, Paper, Stack, Typography } from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { DocumentationButton } from '../../components/DocumentationButton';
import { EmptyState } from '../../components/EmptyState';
import { LoadingState } from '../../components/LoadingState';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { QueryErrorNotice } from '../../components/QueryErrorNotice';
import { RouterButton, RouterLink } from '../../components/RouterLink';
import { SearchField } from '../../components/SearchField';
import { containsNeedle, searchNeedle } from '../../components/textSearch';
import { SolutionPackIcon } from '../../components/systemIcons';
import { CatalogSolutionIcon } from './CatalogSolutionIcon';
import { applicationsOptions, catalogOptions } from './queryOptions';
import type { ApplicationSummary, CatalogEntry } from './schemas';

const gridStyles = {
  display: 'grid',
  gap: 2,
  gridTemplateColumns: { md: 'repeat(2, minmax(0, 1fr))' },
  listStyle: 'none',
  m: 0,
  mt: 2,
  p: 0,
} as const;

const InstalledPack = ({
  application,
  hasIcon,
}: {
  application: ApplicationSummary;
  /** Whether the catalogue lists the pack with an icon. */
  hasIcon: boolean;
}) => {
  const { t } = useTranslation();
  return (
    <Paper component="li" sx={{ p: 2.5 }}>
      <Stack
        direction="row"
        spacing={2}
        sx={{ alignItems: 'center', justifyContent: 'space-between' }}
      >
        <Stack direction="row" spacing={2} sx={{ minWidth: 0 }}>
          <CatalogSolutionIcon hasIcon={hasIcon} packId={application.pack_id} />
          <Box sx={{ minWidth: 0 }}>
            <Typography component="h3" variant="h6">
              <RouterLink
                params={{ applicationId: application.id }}
                to="/manage/solutions/installed/$applicationId"
                underline="hover"
              >
                {application.pack_name}
              </RouterLink>
            </Typography>
            <Typography color="textSecondary" variant="body2">
              {t('common.versionNumber', {
                version: application.pack_version,
              })}
            </Typography>
          </Box>
        </Stack>
        {application.state !== 'completed' && (
          <Chip
            color="warning"
            label={t('solutions.incomplete')}
            variant="outlined"
          />
        )}
      </Stack>
    </Paper>
  );
};

const AvailablePack = ({ pack }: { pack: CatalogEntry }) => {
  const { t } = useTranslation();
  const missing = pack.prerequisites.filter(({ installed }) => !installed);
  return (
    <Paper component="li" sx={{ display: 'flex', gap: 2, p: 2.5 }}>
      <CatalogSolutionIcon hasIcon={pack.has_icon} packId={pack.id} />
      <Stack spacing={1} sx={{ flexGrow: 1, minWidth: 0 }}>
        <Typography component="h3" variant="h6">
          {pack.name}
        </Typography>
        {pack.sample_data && (
          <Chip
            label={t('solutions.hasSampleData')}
            size="small"
            sx={{ alignSelf: 'flex-start' }}
            variant="outlined"
          />
        )}
        <Typography color="textSecondary" sx={{ flexGrow: 1 }}>
          {pack.description}
        </Typography>
        {missing.length > 0 && (
          <Typography color="textSecondary" variant="body2">
            {t('solutions.alsoInstalls', {
              names: missing.map(({ name }) => name).join(', '),
            })}
          </Typography>
        )}
        {pack.version ? (
          <RouterButton
            aria-label={t('solutions.setUpNamed', { name: pack.name })}
            params={{ packId: pack.id }}
            sx={{ alignSelf: 'flex-start' }}
            to="/manage/solutions/$packId"
            variant="outlined"
          >
            {t('solutions.setUp')}
          </RouterButton>
        ) : (
          <Typography variant="body2">{t('solutions.unsupported')}</Typography>
        )}
      </Stack>
    </Paper>
  );
};

/** Ready-made setups for the workspace: those installed and those on offer. */
export const SolutionsPage = () => {
  const { t } = useTranslation();
  const catalog = useQuery(catalogOptions());
  const applications = useQuery(applicationsOptions());
  // One left part-way has added things as well, and can be undone.
  const installed = applications.data?.filter(
    ({ state }) => state !== 'undone' && state !== 'running',
  );
  const available = catalog.data?.filter((pack) => !pack.installed);
  const [filter, setFilter] = useState('');
  const needle = searchNeedle(filter);
  const matching = available?.filter((pack) =>
    containsNeedle(`${pack.name} ${pack.description}`, needle),
  );
  return (
    <PageContainer>
      <PageHeader
        actions={<DocumentationButton page="solutionPacks" />}
        description={t('solutions.description')}
        icon={SolutionPackIcon}
        title={t('solutions.title')}
      />
      <Stack spacing={4} sx={{ mt: 3 }}>
        <QueryErrorNotice
          error={applications.error}
          isRetrying={applications.isFetching}
          onRetry={() => void applications.refetch()}
        />
        {installed && installed.length > 0 && (
          <section>
            <Typography component="h2" variant="h5">
              {t('solutions.installed')}
            </Typography>
            <Box component="ul" sx={gridStyles}>
              {installed.map((application) => (
                <InstalledPack
                  application={application}
                  hasIcon={
                    catalog.data?.some(
                      (pack) =>
                        pack.id === application.pack_id && pack.has_icon,
                    ) ?? false
                  }
                  key={application.id}
                />
              ))}
            </Box>
          </section>
        )}
        <section>
          <Stack
            direction={{ xs: 'column', sm: 'row' }}
            spacing={2}
            sx={{
              alignItems: { sm: 'center' },
              justifyContent: 'space-between',
              mb: 2,
            }}
          >
            <Typography component="h2" variant="h5">
              {t('solutions.available')}
            </Typography>
            {available && available.length > 0 && (
              <SearchField
                label={t('solutions.filter')}
                onChange={(event) => setFilter(event.target.value)}
                size="small"
                type="search"
                value={filter}
              />
            )}
          </Stack>
          <QueryErrorNotice
            error={catalog.error}
            isRetrying={catalog.isFetching}
            onRetry={() => void catalog.refetch()}
          />
          {catalog.isPending && (
            <LoadingState delayed>{t('solutions.loading')}</LoadingState>
          )}
          {available?.length === 0 && (
            <Paper>
              <EmptyState
                icon={SolutionPackIcon}
                title={t('solutions.noneAvailable')}
              />
            </Paper>
          )}
          {/* Rendered before it has text, so screen readers announce it. */}
          {available && available.length > 0 && (
            <Typography color="textSecondary" role="status">
              {matching?.length ? null : t('solutions.noMatches')}
            </Typography>
          )}
          {matching && matching.length > 0 && (
            <Box component="ul" sx={gridStyles}>
              {matching.map((pack) => (
                <AvailablePack key={pack.id} pack={pack} />
              ))}
            </Box>
          )}
        </section>
      </Stack>
    </PageContainer>
  );
};
