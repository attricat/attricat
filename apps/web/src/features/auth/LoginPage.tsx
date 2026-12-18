import {
  Alert,
  Button,
  MenuItem,
  Stack,
  TextField,
  Typography,
  Divider,
} from '@mui/material';
import { useForm } from '@tanstack/react-form';
import { useMutation, useQuery } from '@tanstack/react-query';
import { Navigate, useNavigate } from '@tanstack/react-router';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { AppLoading } from '../../components/LoadingState';
import { useExclusiveMutation } from '../../components/useExclusiveMutation';
import {
  type SampleLogins,
  discoverWorkspace,
  login,
  startSingleSignOnByEmail,
} from './api';
import { authQueryKeys } from './queryKeys';
import { leaveForProvider } from './returnLocation';
import { SignInEmailField, SignInPasswordField } from './CredentialFields';
import { SingleSignOnButton } from './SingleSignOnButton';
import { RouterButton } from '../../components/RouterLink';
import { useSignInLookups, useWorkspaceSampleLogins } from './useSignInLookups';
import { LoginShell, LoginTitle } from './LoginShell';
import { inlineActionSx } from './loginStyles';
import { PendingSignInStep } from './SignInSteps';
import { usePasswordSignIn } from './useSignIn';

const devLoginDefaults = import.meta.env.DEV
  ? {
      email: 'owner@example.test',
      loginIdentifier: 'default.local',
      password: 'test',
    }
  : { email: '', loginIdentifier: '', password: '' };

/** Demo visitors start as an editor, with the other roles one pick away;
 * development starts as the owner. */
const defaultSampleRole = (samples: SampleLogins) =>
  samples.demo ? 'editor' : 'owner';

export const WorkspaceLoginPage = () => {
  const { pending, samples, singleWorkspace } = useSignInLookups();
  if (pending) return <AppLoading contained />;
  // Single-workspace deployments, demos included, and sample accounts start
  // at their workspace's password step.
  const workspace = singleWorkspace ?? samples?.login_identifier;
  if (workspace)
    return (
      <>
        <AppLoading contained />
        <Navigate
          params={{ identifier: workspace }}
          replace
          to="/login/$identifier"
        />
      </>
    );
  return <AccountLoginForm />;
};

/** Signs in to a workspace named by its identifier. */
export const WorkspaceIdentifierPage = () => {
  const { pending } = useSignInLookups();
  if (pending) return <AppLoading contained />;
  return (
    <WorkspaceLoginForm defaultIdentifier={devLoginDefaults.loginIdentifier} />
  );
};

/**
 * Signs in with an email address alone: the password, or single sign-on
 * through the provider the email's domain is routed to. The account's
 * workspaces are offered once the sign-in is proven.
 */
const AccountLoginForm = () => {
  const { t } = useTranslation();
  const signIn = usePasswordSignIn();
  const submitPassword = useExclusiveMutation({
    meta: { toast: false },
    mutationFn: async (credentials: { email: string; password: string }) =>
      signIn.handle(await login(credentials)),
  });
  const singleSignOn = useMutation({
    meta: { toast: false },
    mutationFn: (email: string) => startSingleSignOnByEmail(email.trim()),
    onSuccess: ({ authorization_url }) => leaveForProvider(authorization_url),
  });
  const [emailMissing, setEmailMissing] = useState(false);
  const submitting =
    submitPassword.isPending ||
    singleSignOn.isPending ||
    singleSignOn.isSuccess;
  const form = useForm({
    defaultValues: {
      email: devLoginDefaults.email,
      password: devLoginDefaults.password,
    },
    onSubmit: ({ value }) => submitPassword.submit(value),
  });
  if (signIn.pending)
    return (
      <PendingSignInStep
        onRestart={() => {
          submitPassword.reset();
          signIn.restart();
        }}
        onResult={signIn.handle}
        pending={signIn.pending}
      />
    );
  return (
    <LoginShell onSubmit={() => form.handleSubmit()}>
      <LoginTitle>{t('auth.signIn')}</LoginTitle>
      <form.Field name="email">
        {(field) => (
          <SignInEmailField
            disabled={submitting}
            onChange={(value) => {
              setEmailMissing(false);
              field.handleChange(value);
            }}
            value={field.state.value}
          />
        )}
      </form.Field>
      <form.Field name="password">
        {(field) => (
          <SignInPasswordField
            disabled={submitting}
            onChange={field.handleChange}
            value={field.state.value}
          />
        )}
      </form.Field>
      <ApiErrorAlert error={submitPassword.error} />
      <RouterButton
        sx={[inlineActionSx, { alignSelf: 'flex-end' }]}
        to="/password-reset"
        variant="text"
      >
        {t('auth.forgotPassword')}
      </RouterButton>
      <Button disabled={submitting} type="submit" variant="contained">
        {t('auth.signIn')}
      </Button>
      <Divider>{t('auth.or')}</Divider>
      {emailMissing && (
        <Alert severity="info">{t('auth.singleSignOnNeedsEmail')}</Alert>
      )}
      <ApiErrorAlert error={singleSignOn.error} />
      <Button
        disabled={submitting}
        onClick={() => {
          const email = form.getFieldValue('email').trim();
          if (!email) {
            setEmailMissing(true);
            return;
          }
          singleSignOn.mutate(email);
        }}
        variant="outlined"
      >
        {t('auth.signInWithSingleSignOn')}
      </Button>
      <RouterButton to="/login/workspace" variant="text">
        {t('auth.signInToWorkspace')}
      </RouterButton>
    </LoginShell>
  );
};

const WorkspaceLoginForm = ({
  defaultIdentifier,
}: {
  defaultIdentifier: string;
}) => {
  const { t } = useTranslation();
  const navigate = useNavigate();
  // Navigating is part of the submission, so the form stays disabled until
  // the next step opens.
  const discover = useExclusiveMutation({
    meta: { toast: false },
    mutationFn: async (loginIdentifier: string) => {
      const workspace = await discoverWorkspace(loginIdentifier);
      await navigate({
        to: '/login/$identifier',
        params: { identifier: workspace.login_identifier },
      });
    },
  });
  const submitting = discover.isPending;
  const form = useForm({
    defaultValues: {
      loginIdentifier: defaultIdentifier,
    },
    onSubmit: ({ value }) => discover.submit(value.loginIdentifier),
  });
  return (
    <LoginShell onSubmit={() => form.handleSubmit()}>
      <LoginTitle>{t('auth.signIn')}</LoginTitle>
      <Typography>{t('auth.workspacePrompt')}</Typography>
      <form.Field name="loginIdentifier">
        {(field) => (
          <TextField
            autoComplete="organization"
            disabled={submitting}
            label={t('auth.workspace')}
            onChange={(event) => field.handleChange(event.target.value)}
            value={field.state.value}
          />
        )}
      </form.Field>
      <ApiErrorAlert error={discover.error} />
      <Button disabled={submitting} type="submit" variant="contained">
        {t('auth.continue')}
      </Button>
      <RouterButton to="/login" variant="text">
        {t('auth.signInWithEmail')}
      </RouterButton>
    </LoginShell>
  );
};

export const PasswordLoginPage = ({ identifier }: { identifier: string }) => {
  const { pending, samples, singleWorkspace } = useSignInLookups();
  const workspace = useWorkspaceSampleLogins(identifier, samples, !pending);
  if (pending || workspace.pending) return <AppLoading contained />;
  return (
    <PasswordLoginForm
      identifier={identifier}
      samples={workspace.samples}
      singleWorkspace={singleWorkspace === identifier}
    />
  );
};

const PasswordLoginForm = ({
  identifier,
  samples,
  singleWorkspace,
}: {
  identifier: string;
  samples: SampleLogins | null;
  /** The deployment's only workspace, so there is no other to change to. */
  singleWorkspace: boolean;
}) => {
  const { t } = useTranslation();
  // The password form works without this, so a failed lookup hides nothing.
  const discovery = useQuery({
    queryKey: authQueryKeys.discovery(identifier),
    queryFn: () => discoverWorkspace(identifier),
    enabled: !samples?.demo,
    meta: { toast: false },
    retry: false,
    staleTime: Infinity,
  });
  const provider = discovery.data?.oidc;
  // Until discovery answers, or when it fails, the identifier names it.
  const workspaceName = discovery.data?.name || undefined;
  const [passwordRequested, setPasswordRequested] = useState(false);
  const passwordHidden =
    discovery.data?.password_restricted === true && !passwordRequested;
  const steps = usePasswordSignIn();
  const signIn = useExclusiveMutation({
    meta: { toast: false },
    mutationFn: async (credentials: { email: string; password: string }) =>
      steps.handle(
        await login({ ...credentials, loginIdentifier: identifier }),
      ),
  });
  const submitting = signIn.isPending;
  const changeable = !samples?.demo && !singleWorkspace;
  const initialSample =
    samples?.accounts.find(({ role }) => role === defaultSampleRole(samples)) ??
    samples?.accounts[0];
  const form = useForm({
    defaultValues: initialSample
      ? { email: initialSample.email, password: samples?.password ?? '' }
      : { email: devLoginDefaults.email, password: devLoginDefaults.password },
    onSubmit: ({ value }) => signIn.submit(value),
  });
  if (steps.pending)
    return (
      <PendingSignInStep
        onRestart={() => {
          signIn.reset();
          steps.restart();
        }}
        onResult={steps.handle}
        pending={steps.pending}
      />
    );
  return (
    <LoginShell onSubmit={() => form.handleSubmit()}>
      <LoginTitle>
        {t('auth.signInTo', { workspace: workspaceName ?? identifier })}
      </LoginTitle>
      {(workspaceName || changeable) && (
        <Stack
          direction="row"
          spacing={4}
          sx={{ alignItems: 'center', justifyContent: 'space-between' }}
        >
          {workspaceName && (
            <Typography
              color="textSecondary"
              sx={{ minWidth: 0, overflowWrap: 'anywhere' }}
              variant="body2"
            >
              {identifier}
            </Typography>
          )}
          {changeable && (
            <RouterButton sx={inlineActionSx} to="/login" variant="text">
              {t('auth.changeWorkspace')}
            </RouterButton>
          )}
        </Stack>
      )}
      {samples?.demo && <Alert severity="info">{t('auth.demoNotice')}</Alert>}
      {provider && (
        <>
          <SingleSignOnButton
            displayName={provider.display_name}
            loginIdentifier={identifier}
          />
          {!passwordHidden && <Divider>{t('auth.or')}</Divider>}
        </>
      )}
      {passwordHidden ? (
        <Button onClick={() => setPasswordRequested(true)} variant="text">
          {t('auth.usePassword')}
        </Button>
      ) : (
        <>
          {samples && (
            <form.Subscribe selector={(state) => state.values.email}>
              {(email) => (
                // Follows the email field, so typing another address clears it.
                <TextField
                  disabled={submitting}
                  label={t('auth.sampleAccount')}
                  onChange={(event) => {
                    form.setFieldValue('email', event.target.value);
                    form.setFieldValue('password', samples.password);
                  }}
                  select
                  value={
                    samples.accounts.find(
                      (account) => account.email === email.trim().toLowerCase(),
                    )?.email ?? ''
                  }
                >
                  {samples.accounts.map(({ email, role }) => (
                    <MenuItem key={email} value={email}>
                      {t(`auth.sampleRoles.${role}`, { defaultValue: role })} ·{' '}
                      {email}
                    </MenuItem>
                  ))}
                </TextField>
              )}
            </form.Subscribe>
          )}
          <form.Field name="email">
            {(field) => (
              <SignInEmailField
                disabled={submitting}
                onChange={field.handleChange}
                value={field.state.value}
              />
            )}
          </form.Field>
          <form.Field name="password">
            {(field) => (
              <SignInPasswordField
                disabled={submitting}
                onChange={field.handleChange}
                value={field.state.value}
              />
            )}
          </form.Field>
          <ApiErrorAlert error={signIn.error} />
          {!samples?.demo && (
            <RouterButton
              sx={[inlineActionSx, { alignSelf: 'flex-end' }]}
              to="/password-reset"
              variant="text"
            >
              {t('auth.forgotPassword')}
            </RouterButton>
          )}
          <Button disabled={submitting} type="submit" variant="contained">
            {t('auth.signIn')}
          </Button>
        </>
      )}
    </LoginShell>
  );
};
