import {
  FormControlLabel,
  FormHelperText,
  Stack,
  Switch,
  Typography,
} from '@mui/material';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useId } from 'react';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { LoadingState } from '../../components/LoadingState';
import { getTwoStepRequirement, putTwoStepRequirement } from './api';
import { workspaceQueryKeys } from './queryKeys';

/**
 * Requires two-step login of every member who signs in with a password.
 * Members without it set it up when they next open the workspace.
 */
export const TwoStepRequirement = () => {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const helperId = useId();
  const requirement = useQuery({
    queryKey: workspaceQueryKeys.twoStepRequirement(),
    queryFn: getTwoStepRequirement,
  });
  const update = useMutation({
    meta: { toast: false },
    mutationFn: (required: boolean) => putTwoStepRequirement(required),
    onSuccess: (saved) =>
      queryClient.setQueryData(workspaceQueryKeys.twoStepRequirement(), saved),
  });
  return (
    <Stack spacing={1}>
      <Typography component="h2" variant="h6">
        {t('workspace.twoStepTitle')}
      </Typography>
      <Typography color="textSecondary">
        {t('workspace.twoStepDescription')}
      </Typography>
      <ApiErrorAlert error={requirement.error} />
      {requirement.isPending && (
        <LoadingState>{t('workspace.twoStepLoading')}</LoadingState>
      )}
      {requirement.data && (
        <>
          <FormControlLabel
            control={
              <Switch
                checked={requirement.data.required}
                slotProps={{ input: { 'aria-describedby': helperId } }}
                disabled={update.isPending}
                onChange={(event) => update.mutate(event.target.checked)}
              />
            }
            label={t('workspace.twoStepRequired')}
          />
          <FormHelperText id={helperId}>
            {t('workspace.twoStepMembersWithout', {
              count: requirement.data.members_without_two_step,
            })}
          </FormHelperText>
        </>
      )}
      <ApiErrorAlert error={update.error} />
    </Stack>
  );
};
