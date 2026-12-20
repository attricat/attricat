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
import { accountBillingContactCode, accountSoleOwnerCode } from './constants';
import { accountWorkspacesDetailsSchema } from './schemas';

/** What deleting the account does, in the order a person meets it. */
const consequenceKeys = [
  'profile.deleteAccountSignIn',
  'profile.deleteAccountDetails',
  'profile.deleteAccountWork',
] as const;

const confirmationInputId = 'delete-account-confirmation';

/**
 * What the dialog says, next to links to billing, about each refusal that
 * billing can resolve.
 */
const billingRefusalKeys = {
  [accountBillingContactCode]: 'profile.deleteAccountBillingContact',
  [accountSoleOwnerCode]: 'profile.deleteAccountSoleOwnerBilling',
} as const;

const isBillingRefusal = (
  code: string | undefined,
): code is keyof typeof billingRefusalKeys =>
  code !== undefined && code in billingRefusalKeys;

/** A refusal that names workspaces, and those workspaces. */
const refusedWorkspaces = (error: Error | null) => {
  if (!(error instanceof ApiRequestError) || !isBillingRefusal(error.code))
    return null;
  const details = accountWorkspacesDetailsSchema.safeParse(error.details);
  return details.success
    ? {
        messageKey: billingRefusalKeys[error.code],
        // Somebody else's billing is not the person's to settle.
        workspaces: details.data.workspaces.filter(
          (workspace) => !workspace.has_billing_contact,
        ),
      }
    : null;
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
 * Where the deployment bills workspaces, billing is managed outside
 * Attricat. Two refusals are resolved there, so the dialog links to it:
 * whoever pays for a workspace hands billing over or closes the billing
 * account first, and an only owner, who cannot leave the workspace behind,
 * can close the billing account to delete both.
 */
export const DeleteAccountDialog = ({
  email,
  onClose,
  passwordAvailable,
}: {
  email: string;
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
  const refusal = refusedWorkspaces(remove.error);
  const billedWorkspaces = (refusal?.workspaces ?? []).flatMap(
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
      error={billedWorkspaces.length > 0 ? null : remove.error}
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
      {refusal && billedWorkspaces.length > 0 && (
        <Alert severity="error" sx={{ mt: 2 }}>
          <Stack spacing={1} sx={{ alignItems: 'flex-start' }}>
            <span>
              {t(refusal.messageKey, {
                workspace_names: billedWorkspaces
                  .map(({ name }) => name)
                  .join(', '),
              })}
            </span>
            {billedWorkspaces.map(({ id, name, url }) => (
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
