import { Alert, Button, TextField, Typography } from '@mui/material';
import { useForm } from '@tanstack/react-form';
import { skipToken, useQuery } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { useTranslation } from 'react-i18next';
import { ArrowLeftIcon } from 'lucide-react';
import type { ApiErrorCode } from '../../api/errors';
import { ApiRequestError } from '../../api/request';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { useExclusiveMutation } from '../../components/useExclusiveMutation';
import { AuthFormShell, AuthFormTitle } from './AuthFormShell';
import {
  confirmPasswordReset,
  inspectPasswordReset,
  requestPasswordReset,
} from './api';
import { AccountUsernameField } from './CredentialFields';
import { authQueryKeys } from './queryKeys';
import { RouterButton } from '../../components/RouterLink';

const passwordResetInvalidCode =
  'password_reset_invalid' satisfies ApiErrorCode;

export const PasswordResetRequestPage = () => {
  const { t } = useTranslation();
  const request = useExclusiveMutation({
    meta: { toast: false },
    mutationFn: (email: string) => requestPasswordReset(email),
  });
  const form = useForm({
    defaultValues: { email: '' },
    onSubmit: ({ value }) => request.submit(value.email),
  });
  return (
    <AuthFormShell onSubmit={() => form.handleSubmit()}>
      <AuthFormTitle>{t('auth.resetPassword')}</AuthFormTitle>
      {request.isSuccess ? (
        <Typography>{t('auth.resetPasswordSent')}</Typography>
      ) : (
        <>
          <Typography>{t('auth.resetPasswordPrompt')}</Typography>
          <form.Field name="email">
            {(field) => (
              <TextField
                autoComplete="email"
                label={t('auth.email')}
                onChange={(event) => field.handleChange(event.target.value)}
                type="email"
                value={field.state.value}
              />
            )}
          </form.Field>
          <ApiErrorAlert error={request.error} />
          <Button
            disabled={request.isPending}
            type="submit"
            variant="contained"
          >
            {t('auth.sendResetLink')}
          </Button>
        </>
      )}
      <RouterButton startIcon={<ArrowLeftIcon />} to="/login" variant="text">
        {t('auth.backToSignIn')}
      </RouterButton>
    </AuthFormShell>
  );
};

export const PasswordResetConfirmationPage = ({
  token,
}: {
  token?: string;
}) => {
  const { t } = useTranslation();
  const navigate = useNavigate();
  // The account the link resets, so password managers update its login.
  // Looked up once: a refetch must not swap the form out while it is filled.
  const account = useQuery({
    queryKey: authQueryKeys.passwordReset(token ?? ''),
    queryFn: token ? () => inspectPasswordReset(token) : skipToken,
    retry: false,
    staleTime: Infinity,
  });
  // Any other failure leaves the form, whose confirmation reports its own.
  const linkInvalid =
    !token ||
    (account.error instanceof ApiRequestError &&
      account.error.code === passwordResetInvalidCode);
  const confirm = useExclusiveMutation({
    meta: { toast: false },
    mutationFn: ({ password, token }: { password: string; token: string }) =>
      confirmPasswordReset(token, password),
  });
  const form = useForm({
    defaultValues: { confirmPassword: '', password: '' },
    onSubmit: ({ value }) => {
      if (token) confirm.submit({ password: value.password, token });
    },
  });
  return (
    <AuthFormShell onSubmit={() => form.handleSubmit()}>
      <AuthFormTitle>{t('auth.chooseNewPassword')}</AuthFormTitle>
      {confirm.isSuccess ? (
        <>
          <Typography>{t('auth.passwordResetSuccess')}</Typography>
          <Button
            onClick={() => navigate({ to: '/login' })}
            variant="contained"
          >
            {t('auth.goToSignIn')}
          </Button>
        </>
      ) : linkInvalid ? (
        // A link that cannot reset anything offers a new link instead of a
        // form that can only fail.
        <>
          <Alert severity="error">{t('auth.invalidResetLink')}</Alert>
          <RouterButton to="/password-reset" variant="contained">
            {t('auth.requestNewResetLink')}
          </RouterButton>
        </>
      ) : (
        <>
          {account.data && <AccountUsernameField email={account.data.email} />}
          <form.Field
            listeners={{
              // A mismatch shown on the confirmation may be gone now.
              onChange: ({ fieldApi }) =>
                void fieldApi.form.validateField('confirmPassword', 'change'),
            }}
            name="password"
          >
            {(field) => (
              <TextField
                autoComplete="new-password"
                id="new-password"
                label={t('auth.newPassword')}
                name="new-password"
                onChange={(event) => field.handleChange(event.target.value)}
                required
                type="password"
                value={field.state.value}
              />
            )}
          </form.Field>
          <form.Field
            name="confirmPassword"
            validators={{
              onSubmit: ({ value, fieldApi }) =>
                value === fieldApi.form.getFieldValue('password')
                  ? undefined
                  : t('workspace.passwordMismatch'),
            }}
          >
            {(field) => (
              <TextField
                autoComplete="new-password"
                error={field.state.meta.errors.length > 0}
                helperText={field.state.meta.errors[0]}
                id="confirm-password"
                label={t('auth.confirmNewPassword')}
                name="confirm-password"
                onChange={(event) => field.handleChange(event.target.value)}
                required
                type="password"
                value={field.state.value}
              />
            )}
          </form.Field>
          <ApiErrorAlert error={confirm.error} />
          <Button
            disabled={confirm.isPending}
            type="submit"
            variant="contained"
          >
            {t('auth.resetPassword')}
          </Button>
        </>
      )}
      {!confirm.isSuccess && (
        <RouterButton startIcon={<ArrowLeftIcon />} to="/login" variant="text">
          {t('auth.backToSignIn')}
        </RouterButton>
      )}
    </AuthFormShell>
  );
};
