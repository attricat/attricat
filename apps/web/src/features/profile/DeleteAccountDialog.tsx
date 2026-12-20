import { useForm } from '@tanstack/react-form';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { Alert, Box, Link, Stack, TextField, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { ApiRequestError } from '../../api/request';
import { useClientConfig, workspaceBillingUrl } from '../../app/clientConfig';
import { deleteAccount } from '../auth/api';
import { AccountUsernameField } from '../auth/CredentialFields';
import { clearIdentityCache } from '../auth/identityCache';
import { authQueryKeys } from '../auth/queryKeys';
import { FormDialog } from '../../components/FormDialog';
import { publicRoutes } from '../../components/navigation';
import { NewTabIcon } from '../../components/NewTabIcon';
import { toast } from '../../components/toast';
import { accountSoleOwnerCode } from './constants';
import { accountSoleOwnerDetailsSchema } from './schemas';

/** What deleting the account does, in the order a person meets it. */
const consequenceKeys = [
  'profile.deleteAccountSignIn',
  'profile.deleteAccountDetails',
  'profile.deleteAccountWork',
] as const;

const confirmationInputId = 'delete-account-confirmation';

/** The workspaces a refused deletion would have left without an owner. */
const solelyOwnedWorkspaces = (error: Error | null) => {
  if (
    !(error instanceof ApiRequestError) ||
    error.code !== accountSoleOwnerCode
  )
    return [];
  const details = accountSoleOwnerDetailsSchema.safeParse(error.details);
  return details.success ? details.data.workspaces : [];
};

/** A link to a billing page, which lives outside Attricat. */
const BillingLink = ({ href, label }: { href: string; label: string }) => (
  <Link
    href={href}
    rel="noopener noreferrer"
    sx={{ alignItems: 'center', display: 'inline-flex', gap: 1 }}
    target="_blank"
  >
    {label}
    <NewTabIcon />
  </Link>
);

/**
 * Asks before deleting the signed-in account. An account with a password
 * proves it again, as the server requires; one that signs in only through
 * single sign-on types its email address instead, so that a stray click
 * cannot delete it.
 *
 * Where the deployment bills workspaces, the subscription is managed outside
 * Attricat and outlives the account. Someone who manages the workspace is
 * told so first, and an only owner, who cannot leave the workspace behind,
 * is sent to its billing, where closing the account deletes both.
 */
export const DeleteAccountDialog = ({
  email,
  managedWorkspaceId,
  onClose,
  passwordAvailable,
}: {
  email: string;
  /** The active workspace, when the person manages it and so its billing. */
  managedWorkspaceId: string | null;
  onClose: () => void;
  /** The account signs in with a password, which deleting must prove. */
  passwordAvailable: boolean;
}) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const navigate = useNavigate();
  const remove = useMutation({
    meta: { toast: false },
    mutationFn: (confirmation: string) =>
      deleteAccount(passwordAvailable ? confirmation : undefined),
    onSuccess: async () => {
      // The account's sessions ended with it, this browser's included.
      clearIdentityCache(client);
      client.setQueryData(authQueryKeys.session(), null);
      toast.success(t('profile.accountDeleted'));
      await navigate({ to: publicRoutes.login, ignoreBlocker: true });
    },
  });
  const { config } = useClientConfig();
  const billingUrl = managedWorkspaceId
    ? workspaceBillingUrl(config, managedWorkspaceId)
    : null;
  const billedSoleOwnerships = solelyOwnedWorkspaces(remove.error).flatMap(
    ({ id, name }) => {
      const url = workspaceBillingUrl(config, id);
      return url ? [{ id, name, url }] : [];
    },
  );
  const form = useForm({
    defaultValues: { confirmation: '' },
    onSubmit: ({ value }) => remove.mutate(value.confirmation),
  });
  return (
    <FormDialog
      description={t('profile.deleteAccountWarning')}
      destructive
      // Said below instead, with the way out through billing.
      error={billedSoleOwnerships.length > 0 ? null : remove.error}
      isPending={remove.isPending}
      onClose={onClose}
      onSubmit={() => void form.handleSubmit()}
      submitLabel={t('profile.deleteAccount')}
      title={t('profile.deleteAccountTitle')}
    >
      <Box component="ul" sx={{ color: 'text.secondary', mb: 3, mt: 2, pl: 5 }}>
        {consequenceKeys.map((key) => (
          <Typography component="li" key={key} sx={{ mb: 1 }} variant="body2">
            {t(key)}
          </Typography>
        ))}
      </Box>
      {billingUrl && (
        <Alert severity="warning" sx={{ mb: 3 }}>
          <Stack spacing={1} sx={{ alignItems: 'flex-start' }}>
            <span>{t('profile.deleteAccountBillingNotice')}</span>
            <BillingLink
              href={billingUrl}
              label={t('profile.deleteAccountOpenBilling')}
            />
          </Stack>
        </Alert>
      )}
      {passwordAvailable && <AccountUsernameField email={email} />}
      <form.Field
        name="confirmation"
        validators={
          passwordAvailable
            ? undefined
            : {
                onSubmit: ({ value }) =>
                  value.trim().toLowerCase() === email.toLowerCase()
                    ? undefined
                    : t('profile.deleteAccountEmailMismatch'),
              }
        }
      >
        {(field) => (
          <TextField
            autoComplete={passwordAvailable ? 'current-password' : 'off'}
            disabled={remove.isPending}
            error={field.state.meta.errors.length > 0}
            fullWidth
            helperText={field.state.meta.errors[0]}
            id={confirmationInputId}
            label={
              passwordAvailable
                ? t('profile.currentPassword')
                : t('profile.deleteAccountConfirmEmail', { email })
            }
            margin="dense"
            name={passwordAvailable ? 'current-password' : 'confirm-email'}
            onBlur={field.handleBlur}
            onChange={(event) => field.handleChange(event.target.value)}
            required
            type={passwordAvailable ? 'password' : 'email'}
            value={field.state.value}
          />
        )}
      </form.Field>
      {billedSoleOwnerships.length > 0 && (
        <Alert severity="error" sx={{ mt: 2 }}>
          <Stack spacing={1} sx={{ alignItems: 'flex-start' }}>
            <span>
              {t('profile.deleteAccountSoleOwnerBilling', {
                workspace_names: billedSoleOwnerships
                  .map(({ name }) => name)
                  .join(', '),
              })}
            </span>
            {billedSoleOwnerships.map(({ id, name, url }) => (
              <BillingLink
                href={url}
                key={id}
                label={t('profile.deleteAccountWorkspaceBilling', {
                  workspace: name,
                })}
              />
            ))}
          </Stack>
        </Alert>
      )}
    </FormDialog>
  );
};
