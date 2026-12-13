import { useForm } from '@tanstack/react-form';
import { useNavigate } from '@tanstack/react-router';
import { useQuery } from '@tanstack/react-query';
import { Alert, Button, Stack, TextField, Typography } from '@mui/material';
import { useState, type ReactNode } from 'react';
import { Trans, useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { Detail, DetailList } from '../../components/DetailList';
import { useInitialFocus } from '../../components/initialFocus';
import { LoadingState } from '../../components/LoadingState';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { RouterButton } from '../../components/RouterLink';
import { SectionPaper } from '../../components/SectionPaper';
import { CommandLineIcon } from '../../components/systemIcons';
import { useExclusiveMutation } from '../../components/useExclusiveMutation';
import { Timestamp } from '../../time/Timestamp';
import { capabilities } from '../auth/capabilities';
import { sessionOptions } from '../auth/queryOptions';
import { useCan } from '../auth/useCan';
import { approveCliLogin, denyCliLogin, fetchCliLogin } from './api';
import {
  cliLoginDecisions,
  cliLoginFormMaxWidth,
  cliLoginPath,
  cliLoginTokenLifetimeDays,
  loopbackCallbackOrigin,
  userCodeLength,
  userCodePlaceholder,
} from './constants';
import { cliLoginQueryKeys } from './queryKeys';

type Decision = keyof typeof cliLoginDecisions;

const CliLoginLayout = ({ children }: { children: ReactNode }) => {
  const { t } = useTranslation();
  return (
    <PageContainer>
      <Stack spacing={3} sx={{ maxWidth: cliLoginFormMaxWidth, mx: 'auto' }}>
        <PageHeader
          description={t('cliLogin.description')}
          icon={CommandLineIcon}
          title={t('cliLogin.title')}
        />
        {children}
      </Stack>
    </PageContainer>
  );
};

/** Asks for the code `acli login --device` shows. */
const EnterCode = () => {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const formRef = useInitialFocus<HTMLFormElement>();
  const form = useForm({
    defaultValues: { code: '' },
    onSubmit: ({ value }) =>
      navigate({ to: cliLoginPath, search: { code: value.code.trim() } }),
  });
  return (
    <SectionPaper>
      <Stack
        ref={formRef}
        component="form"
        onSubmit={(event) => {
          event.preventDefault();
          void form.handleSubmit();
        }}
        spacing={2}
      >
        <Typography>{t('cliLogin.enterCode')}</Typography>
        <form.Field name="code">
          {(field) => (
            <TextField
              required
              autoComplete="off"
              label={t('cliLogin.code')}
              onChange={(event) => field.handleChange(event.target.value)}
              placeholder={userCodePlaceholder}
              slotProps={{
                htmlInput: {
                  autoCapitalize: 'characters',
                  maxLength: userCodeLength,
                  spellCheck: false,
                },
              }}
              value={field.state.value}
            />
          )}
        </form.Field>
        <Button
          sx={{ alignSelf: 'flex-start' }}
          type="submit"
          variant="contained"
        >
          {t('cliLogin.continue')}
        </Button>
      </Stack>
    </SectionPaper>
  );
};

const EnterAnotherCode = () => {
  const { t } = useTranslation();
  return (
    <RouterButton sx={{ alignSelf: 'flex-start' }} to={cliLoginPath}>
      {t('cliLogin.enterAnotherCode')}
    </RouterButton>
  );
};

/** Shows who is asking, and approves or denies it. */
const DecideLogin = ({ userCode }: { userCode: string }) => {
  const { t } = useTranslation();
  const canApprove = useCan(capabilities.tokensManage);
  const session = useQuery(sessionOptions());
  const login = useQuery({
    queryKey: cliLoginQueryKeys.request(userCode),
    queryFn: () => fetchCliLogin(userCode),
    retry: false,
  });
  const [decided, setDecided] = useState<Decision>();
  const decide = useExclusiveMutation({
    meta: { toast: false },
    mutationFn: (decision: Decision) =>
      decision === cliLoginDecisions.approved
        ? approveCliLogin(userCode)
        : denyCliLogin(userCode),
    onSuccess: ({ redirect_url }, decision) => {
      setDecided(decision);
      // A listening acli learns the decision from this one address.
      if (redirect_url?.startsWith(loopbackCallbackOrigin))
        window.location.assign(redirect_url);
    },
  });

  if (login.isPending)
    return <LoadingState>{t('cliLogin.loading')}</LoadingState>;
  if (login.isError)
    return (
      <>
        <ApiErrorAlert error={login.error} />
        <EnterAnotherCode />
      </>
    );
  if (decided)
    return (
      <Alert
        severity={decided === cliLoginDecisions.approved ? 'success' : 'info'}
      >
        {decided === cliLoginDecisions.approved
          ? t('cliLogin.approved')
          : t('cliLogin.denied')}
      </Alert>
    );
  if (login.data.decision)
    return (
      <>
        <Alert severity="info">{t('cliLogin.alreadyDecided')}</Alert>
        <EnterAnotherCode />
      </>
    );

  return (
    <>
      <SectionPaper>
        <Stack spacing={2.5}>
          <Typography>
            <Trans
              components={{ strong: <strong /> }}
              i18nKey="cliLogin.request"
              values={{
                client: login.data.client_name,
                workspace: session.data?.workspace_name ?? '',
              }}
            />
          </Typography>
          <DetailList>
            <Detail label={t('cliLogin.code')} mono>
              {login.data.user_code}
            </Detail>
            <Detail label={t('cliLogin.expires')}>
              <Timestamp value={login.data.expires_at} />
            </Detail>
          </DetailList>
          <Alert severity={login.data.listening ? 'info' : 'warning'}>
            {login.data.listening
              ? t('cliLogin.matchCode')
              : t('cliLogin.startedElsewhere')}
          </Alert>
          <Typography color="textSecondary" variant="body2">
            {t('cliLogin.grants', { days: cliLoginTokenLifetimeDays })}
          </Typography>
          {!canApprove && (
            <Alert severity="info">{t('profile.tokenUnavailable')}</Alert>
          )}
        </Stack>
      </SectionPaper>
      <ApiErrorAlert error={decide.error} />
      <Stack direction="row" spacing={1.5} sx={{ justifyContent: 'flex-end' }}>
        <Button
          disabled={decide.isPending}
          onClick={() => decide.submit(cliLoginDecisions.denied)}
        >
          {t('cliLogin.deny')}
        </Button>
        <Button
          disabled={!canApprove || decide.isPending}
          onClick={() => decide.submit(cliLoginDecisions.approved)}
          variant="contained"
        >
          {t('cliLogin.approve')}
        </Button>
      </Stack>
    </>
  );
};

export const CliLoginPage = ({ code }: { code?: string }) => (
  <CliLoginLayout>
    {code ? <DecideLogin key={code} userCode={code} /> : <EnterCode />}
  </CliLoginLayout>
);
