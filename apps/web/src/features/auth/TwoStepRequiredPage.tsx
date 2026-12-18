import { Button, Typography } from '@mui/material';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { AppLoading } from '../../components/LoadingState';
import { useExclusiveMutation } from '../../components/useExclusiveMutation';
import { verifySessionTwoStep } from './api';
import { LoginLayout } from './LoginLayout';
import { LoginShell, LoginTitle } from './LoginShell';
import { twoStepStatusOptions } from './queryOptions';
import { authQueryKeys } from './queryKeys';
import type { Session } from './schemas';
import { TwoStepCodeForm } from './SignInSteps';
import { TotpEnrolment } from './TwoStepEnrolment';

/**
 * Holds back a workspace that requires two-step login until this session
 * passes it: by setting it up, or with a code when it is set up already.
 */
export const TwoStepRequiredPage = ({
  onSignOut,
  session,
}: {
  onSignOut: () => void;
  session: Session;
}) => {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const status = useQuery(twoStepStatusOptions());
  const refreshSession = () =>
    queryClient.invalidateQueries({ queryKey: authQueryKeys.session() });
  return (
    <LoginLayout>
      {status.isPending ? (
        <AppLoading contained />
      ) : status.data?.enabled ? (
        <SessionCodeForm onSignOut={onSignOut} />
      ) : (
        <LoginShell onSubmit={() => undefined}>
          <LoginTitle>{t('twoStep.requiredTitle')}</LoginTitle>
          <Typography>
            {t('twoStep.requiredDescription', {
              workspace: session.workspace_name,
            })}
          </Typography>
          <ApiErrorAlert error={status.error} />
          {status.data && (
            <TotpEnrolment onEnabled={() => void refreshSession()} />
          )}
          <Button onClick={onSignOut} variant="text">
            {t('navigation.signOut')}
          </Button>
        </LoginShell>
      )}
    </LoginLayout>
  );
};

const SessionCodeForm = ({ onSignOut }: { onSignOut: () => void }) => {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const verify = useExclusiveMutation({
    meta: { toast: false },
    mutationFn: (value: string) => verifySessionTwoStep(value.trim()),
    onSuccess: (session) =>
      queryClient.setQueryData(authQueryKeys.session(), session),
  });
  return (
    <TwoStepCodeForm verify={verify}>
      <Button onClick={onSignOut} variant="text">
        {t('navigation.signOut')}
      </Button>
    </TwoStepCodeForm>
  );
};
