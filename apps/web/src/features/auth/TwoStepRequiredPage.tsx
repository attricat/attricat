import { Button, Typography } from '@mui/material';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { AppLoading } from '../../components/LoadingState';
import { useExclusiveMutation } from '../../components/useExclusiveMutation';
import { fetchTwoStepStatus, verifySessionTwoStep } from './api';
import { LoginLayout } from './LoginLayout';
import { LoginShell, LoginTitle } from './LoginShell';
import { authQueryKeys } from './queryKeys';
import type { Session } from './schemas';
import { TwoStepCodeField } from './SignInSteps';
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
  const status = useQuery({
    queryKey: authQueryKeys.twoStep(),
    queryFn: fetchTwoStepStatus,
  });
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
  const [code, setCode] = useState('');
  const [recovery, setRecovery] = useState(false);
  const verify = useExclusiveMutation({
    meta: { toast: false },
    mutationFn: (value: string) => verifySessionTwoStep(value.trim()),
    onSuccess: (session) =>
      queryClient.setQueryData(authQueryKeys.session(), session),
  });
  return (
    <LoginShell onSubmit={() => verify.submit(code)}>
      <LoginTitle>{t('twoStep.signInTitle')}</LoginTitle>
      <Typography>
        {t(recovery ? 'twoStep.recoveryPrompt' : 'twoStep.codePrompt')}
      </Typography>
      <TwoStepCodeField
        disabled={verify.isPending}
        onChange={setCode}
        recovery={recovery}
        value={code}
      />
      <ApiErrorAlert error={verify.error} />
      <Button disabled={verify.isPending} type="submit" variant="contained">
        {t('auth.continue')}
      </Button>
      <Button
        onClick={() => {
          setRecovery(!recovery);
          setCode('');
        }}
        variant="text"
      >
        {t(recovery ? 'twoStep.useAuthenticator' : 'twoStep.useRecoveryCode')}
      </Button>
      <Button onClick={onSignOut} variant="text">
        {t('navigation.signOut')}
      </Button>
    </LoginShell>
  );
};
