import { startRoute } from '../../components/navigation';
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
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Navigate, useNavigate } from '@tanstack/react-router';
import { type ReactNode, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { AppLoading } from '../../components/LoadingState';
import { useExclusiveMutation } from '../../components/useExclusiveMutation';
import { useInitialFocus } from '../../components/initialFocus';
import { authFormWidth } from './AuthFormShell';
import {
  type SampleLogins,
  discoverWorkspace,
  fetchSampleLogins,
  login,
} from './api';
import { authQueryKeys } from './queryKeys';
import { takeReturnLocation } from './returnLocation';
import { SignInEmailField, SignInPasswordField } from './CredentialFields';
import { SingleSignOnButton } from './SingleSignOnButton';
import { RouterButton } from '../../components/RouterLink';
import { useClientConfig } from '../../app/clientConfig';

const devLoginDefaults = import.meta.env.DEV
  ? {
      email: 'owner@example.test',
      loginIdentifier: 'default.local',
      password: 'test',
    }
  : { email: '', loginIdentifier: '', password: '' };

/** Settles to `null` without seeded accounts or when the lookup fails. */
const useSampleLogins = () => {
  const query = useQuery({
    queryKey: authQueryKeys.sampleLogins(),
    queryFn: fetchSampleLogins,
    retry: false,
    staleTime: Infinity,
  });
  return { samples: query.data ?? null, pending: query.isPending };
};

/** The identifier of the deployment's only workspace, or `null` when people
 * choose one. A failed lookup falls back to choosing. */
const useSignInWorkspace = () => {
  const { config, pending } = useClientConfig();
  return { identifier: config?.sign_in_workspace ?? null, pending };
};

/** Demo visitors start as an editor, with owner and admin one pick away;
 * development starts as the owner. */
const defaultSampleRole = (samples: SampleLogins) =>
  samples.demo ? 'editor' : 'owner';

export const WorkspaceLoginPage = () => {
  const { samples, pending } = useSampleLogins();
  const single = useSignInWorkspace();
  if (pending || single.pending) return <AppLoading contained />;
  // Single-workspace deployments, demos included, start at the password step.
  if (single.identifier)
    return (
      <Navigate
        params={{ identifier: single.identifier }}
        replace
        to="/login/$identifier"
      />
    );
  return (
    <WorkspaceLoginForm
      defaultIdentifier={
        samples?.login_identifier ?? devLoginDefaults.loginIdentifier
      }
    />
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
    </LoginShell>
  );
};

export const PasswordLoginPage = ({ identifier }: { identifier: string }) => {
  const { samples, pending } = useSampleLogins();
  const single = useSignInWorkspace();
  if (pending || single.pending) return <AppLoading contained />;
  return (
    <PasswordLoginForm
      identifier={identifier}
      samples={samples?.login_identifier === identifier ? samples : null}
      singleWorkspace={single.identifier === identifier}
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
  const navigate = useNavigate();
  const queryClient = useQueryClient();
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
  const signIn = useExclusiveMutation({
    meta: { toast: false },
    mutationFn: async ({
      email,
      password,
    }: {
      email: string;
      password: string;
    }) => {
      const session = await login(identifier, email, password);
      queryClient.clear();
      queryClient.setQueryData(authQueryKeys.session(), session);
      await navigate({ replace: true, to: takeReturnLocation() ?? startRoute });
    },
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

/** A text button that lines up with the edge of the fields around it. */
const inlineActionSx = { flexShrink: 0, minWidth: 0, px: 0 } as const;

const LoginTitle = ({ children }: { children: ReactNode }) => (
  <Typography component="h1" sx={{ overflowWrap: 'anywhere' }} variant="h3">
    {children}
  </Typography>
);

/** The form of one sign-in step; `LoginLayout` frames it. */
const LoginShell = ({
  children,
  onSubmit,
}: {
  children: ReactNode;
  onSubmit: () => void;
}) => {
  const formRef = useInitialFocus<HTMLFormElement>();
  return (
    <Stack
      component="form"
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit();
      }}
      ref={formRef}
      spacing={4}
      sx={{ maxWidth: authFormWidth, width: '100%' }}
      useFlexGap
    >
      {children}
    </Stack>
  );
};
