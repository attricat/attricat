import { Alert, Button, Stack, TextField, Typography } from '@mui/material';
import { useForm } from '@tanstack/react-form';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { NarrowPage } from '../../components/CenteredPage';
import { useInitialFocus } from '../../components/initialFocus';
import { PageHeader } from '../../components/PageHeader';
import { InvitationIcon } from '../../components/systemIcons';
import { RouterButton } from '../../components/RouterLink';
import { login } from '../auth/api';
import { sessionOptions } from '../auth/queryOptions';
import {
  SignInEmailField,
  SignInPasswordField,
} from '../auth/CredentialFields';
import { SingleSignOnButton } from '../auth/SingleSignOnButton';
import { PendingSignInStep } from '../auth/SignInSteps';
import { usePasswordSignIn } from '../auth/useSignIn';
import { acceptInvitation } from './api';
import { invitationSignInOptions } from './queryOptions';

/**
 * Accepts with an existing account's password, which also signs in. `steps`
 * holds the step after the password, which its owner also reads.
 */
const PasswordInvitationForm = ({
  identifier,
  secret,
  steps,
}: {
  identifier: string;
  secret: string;
  steps: ReturnType<typeof usePasswordSignIn>;
}) => {
  const { t } = useTranslation();
  const signIn = useMutation({
    meta: { toast: false },
    mutationFn: async ({
      email,
      password,
    }: {
      email: string;
      password: string;
    }) =>
      steps.handle(
        await login({
          email,
          invitationSecret: secret,
          loginIdentifier: identifier,
          password,
        }),
      ),
  });
  const form = useForm({
    defaultValues: { email: '', password: '' },
    onSubmit: ({ value }) => signIn.mutate(value),
  });
  // Each "Start over" focuses the password form again.
  const [restarts, setRestarts] = useState(0);
  const passwordFormRef = useInitialFocus<HTMLFormElement>(
    steps.pending ? null : String(restarts),
  );
  // The invitation names its workspace, so only a second step can follow.
  if (steps.pending)
    return (
      <PendingSignInStep
        onRestart={() => {
          signIn.reset();
          steps.restart();
          setRestarts((count) => count + 1);
        }}
        onResult={steps.handle}
        pending={steps.pending}
        titleComponent="h2"
      />
    );
  return (
    <Stack
      component="form"
      onSubmit={(event) => {
        event.preventDefault();
        form.handleSubmit();
      }}
      ref={passwordFormRef}
      spacing={2}
    >
      <Typography color="textSecondary" variant="body2">
        {t('workspace.acceptWithPasswordHint')}
      </Typography>
      <form.Field name="email">
        {(field) => (
          <SignInEmailField
            onChange={field.handleChange}
            value={field.state.value}
          />
        )}
      </form.Field>
      <form.Field name="password">
        {(field) => (
          <SignInPasswordField
            onChange={field.handleChange}
            value={field.state.value}
          />
        )}
      </form.Field>
      <ApiErrorAlert error={signIn.error} />
      <Button disabled={signIn.isPending} type="submit" variant="contained">
        {t('workspace.signInToAccept')}
      </Button>
      <RouterButton to="/password-reset" variant="text">
        {t('auth.forgotPassword')}
      </RouterButton>
    </Stack>
  );
};

/** The ways to accept for someone who is not signed in. */
const SignedOutInvitation = ({ secret }: { secret: string }) => {
  const { t } = useTranslation();
  const options = useQuery(invitationSignInOptions(secret));
  const steps = usePasswordSignIn();
  const identifier = options.data?.login_identifier;
  return (
    <Stack spacing={2} sx={{ mt: 3 }}>
      <ApiErrorAlert error={options.error} />
      {options.isSuccess && !options.data && (
        <Alert severity="error">{t('apiErrors.invitation_invalid')}</Alert>
      )}
      {identifier && options.data?.display_name && !steps.pending && (
        <SingleSignOnButton
          displayName={options.data.display_name}
          invitationSecret={secret}
          loginIdentifier={identifier}
        />
      )}
      {identifier && options.data?.password_allowed && (
        <PasswordInvitationForm
          identifier={identifier}
          secret={secret}
          steps={steps}
        />
      )}
    </Stack>
  );
};

export const AcceptInvitationPage = ({
  secret: initialSecret = '',
}: {
  secret?: string;
}) => {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const session = useQuery(sessionOptions());
  const formRef = useInitialFocus<HTMLFormElement>();
  const accept = useMutation({
    meta: { toast: false },
    mutationFn: acceptInvitation,
    onSuccess: async () => {
      // Without `keepDefaultValues`, the next render would put the link's
      // secret back.
      form.reset({ secret: '' }, { keepDefaultValues: true });
      // The new grant changes what the session and every page may show.
      await queryClient.invalidateQueries();
    },
  });
  const form = useForm({
    defaultValues: { secret: initialSecret },
    onSubmit: ({ value }) => accept.mutate(value.secret),
  });
  if (session.isSuccess && !session.data)
    return (
      <NarrowPage>
        <PageHeader icon={InvitationIcon} title={t('workspace.acceptTitle')} />
        <SignedOutInvitation secret={initialSecret} />
      </NarrowPage>
    );
  return (
    <NarrowPage>
      <PageHeader icon={InvitationIcon} title={t('workspace.acceptTitle')} />
      <Stack
        ref={formRef}
        component="form"
        onSubmit={(event) => {
          event.preventDefault();
          form.handleSubmit();
        }}
        spacing={2}
        sx={{ mt: 3 }}
      >
        <form.Field name="secret">
          {(field) => (
            <TextField
              autoComplete="off"
              label={t('workspace.invitationSecret')}
              onChange={(event) => field.handleChange(event.target.value)}
              type="password"
              value={field.state.value}
            />
          )}
        </form.Field>
        <ApiErrorAlert error={accept.error} />
        {accept.isSuccess && (
          <Alert severity="success">{t('workspace.invitationAccepted')}</Alert>
        )}
        <Button disabled={accept.isPending} type="submit" variant="contained">
          {t('workspace.acceptInvitation')}
        </Button>
      </Stack>
    </NarrowPage>
  );
};
