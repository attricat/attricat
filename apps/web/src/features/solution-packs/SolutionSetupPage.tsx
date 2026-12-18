import {
  Alert,
  Box,
  Button,
  Checkbox,
  FormControlLabel,
  FormHelperText,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import { useForm } from '@tanstack/react-form';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { LoadingState } from '../../components/LoadingState';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { QueryErrorNotice } from '../../components/QueryErrorNotice';
import { RouterButton } from '../../components/RouterLink';
import { SectionPaper } from '../../components/SectionPaper';
import { SolutionPackIcon } from '../../components/systemIcons';
import { reviewInstall } from './api';
import { maximumPrefixLength, prefixPattern } from './constants';
import { solutionPackQueryKeys } from './queryKeys';
import { catalogOptions } from './queryOptions';
import type { CatalogEntry } from './schemas';

const SolutionSetupForm = ({ pack }: { pack: CatalogEntry }) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const navigate = useNavigate();
  const review = useMutation({
    mutationFn: reviewInstall,
    meta: { toast: false },
    onSuccess: (install) => {
      client.setQueryData(solutionPackQueryKeys.install(install.id), install);
      return navigate({
        params: { installId: install.id },
        to: '/manage/solutions/installs/$installId',
      });
    },
  });
  const form = useForm({
    defaultValues: { prefix: pack.default_prefix, sampleData: false },
    onSubmit: ({ value }) =>
      review.mutate({
        include_sample_data: value.sampleData,
        pack_id: pack.id,
        prefixes: { [pack.id]: value.prefix },
      }),
  });
  const missing = pack.prerequisites.filter(({ installed }) => !installed);
  return (
    <SectionPaper>
      <Stack
        component="form"
        onSubmit={(event) => {
          event.preventDefault();
          void form.handleSubmit();
        }}
        spacing={2.5}
      >
        {missing.length > 0 && (
          <Alert severity="info">
            {t('solutions.alsoInstalls', {
              names: missing.map(({ name }) => name).join(', '),
            })}
          </Alert>
        )}
        {pack.sample_data && (
          <form.Field name="sampleData">
            {(field) => (
              <Box>
                <FormControlLabel
                  control={
                    <Checkbox
                      checked={field.state.value}
                      onChange={(_, checked) => field.handleChange(checked)}
                    />
                  }
                  label={t('solutions.includeSampleData')}
                />
                <FormHelperText>{t('solutions.sampleDataHint')}</FormHelperText>
              </Box>
            )}
          </form.Field>
        )}
        <form.Field
          name="prefix"
          validators={{
            onChange: ({ value }) =>
              prefixPattern.test(value) && value.length <= maximumPrefixLength
                ? undefined
                : t('solutions.prefixInvalid', { count: maximumPrefixLength }),
          }}
        >
          {(field) => (
            <TextField
              error={field.state.meta.errors.length > 0}
              helperText={
                field.state.meta.errors[0] ??
                t('solutions.prefixHint', { prefix: field.state.value })
              }
              label={t('solutions.prefix')}
              onBlur={field.handleBlur}
              onChange={(event) => field.handleChange(event.target.value)}
              sx={{ maxWidth: 'sm' }}
              value={field.state.value}
            />
          )}
        </form.Field>
        <ApiErrorAlert error={review.error} />
        <Stack
          direction="row"
          spacing={2}
          sx={{ alignItems: 'center', flexWrap: 'wrap', rowGap: 1 }}
        >
          <Button disabled={review.isPending} type="submit" variant="contained">
            {t(review.isPending ? 'solutions.checking' : 'solutions.continue')}
          </Button>
          <Typography color="textSecondary" variant="body2">
            {t('solutions.nothingChangesYet')}
          </Typography>
        </Stack>
      </Stack>
    </SectionPaper>
  );
};

/** Chooses how a listed pack is installed. */
export const SolutionSetupPage = ({ packId }: { packId: string }) => {
  const { t } = useTranslation();
  const catalog = useQuery(catalogOptions());
  const pack = catalog.data?.find((candidate) => candidate.id === packId);
  return (
    <PageContainer maxWidth="md">
      <PageHeader
        actions={
          <RouterButton to="/manage/solutions">
            {t('solutions.backToSolutions')}
          </RouterButton>
        }
        description={pack?.description}
        icon={SolutionPackIcon}
        title={pack?.name ?? t('solutions.title')}
      />
      <Box sx={{ mt: 3 }}>
        <QueryErrorNotice
          error={catalog.error}
          isRetrying={catalog.isFetching}
          onRetry={() => void catalog.refetch()}
        />
        {catalog.isPending && (
          <LoadingState delayed>{t('solutions.loading')}</LoadingState>
        )}
        {catalog.data && !pack && (
          <Alert severity="info">{t('solutions.notListed')}</Alert>
        )}
        {pack?.installed && (
          <Alert
            action={
              <RouterButton
                color="inherit"
                params={{ applicationId: pack.installed.application_id }}
                to="/manage/solutions/installed/$applicationId"
              >
                {t('solutions.view')}
              </RouterButton>
            }
            severity="info"
          >
            {t('solutions.alreadyInstalled')}
          </Alert>
        )}
        {pack && !pack.version && (
          <Alert severity="warning">{t('solutions.unsupported')}</Alert>
        )}
      </Box>
      {pack?.version && <SolutionSetupForm key={pack.id} pack={pack} />}
    </PageContainer>
  );
};
