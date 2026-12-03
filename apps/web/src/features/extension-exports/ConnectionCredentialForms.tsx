import { Box, Button, Stack, TextField } from '@mui/material';
import { useMutation } from '@tanstack/react-query';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { exchangeAuthorizationCode, updateConnection } from './api';
import { connectionGrantTypes } from './constants';
import { extensionExportQueryKeys } from './queryKeys';
import type { ExtensionConnection } from './schemas';

type ConnectionFormProps = {
  /** An action on the connection, including this form's, is running. */
  busy: boolean;
  connection: ExtensionConnection;
  extensionId: string;
};

/** Exchanges a code the provider issued for the connection's tokens. */
export const AuthorizationCodeForm = ({
  busy,
  connection,
  extensionId,
  onExchanged,
}: ConnectionFormProps & { onExchanged: () => Promise<void> }) => {
  const { t } = useTranslation();
  const [code, setCode] = useState('');
  const [redirectUri, setRedirectUri] = useState('');
  const exchange = useMutation({
    mutationKey: extensionExportQueryKeys.connectionMutations(
      extensionId,
      connection.connection,
    ),
    mutationFn: () =>
      exchangeAuthorizationCode(extensionId, connection.connection, {
        code,
        redirect_uri: redirectUri,
      }),
    onSuccess: () => setCode(''),
    // A refused code can also change the connection on the server.
    onSettled: onExchanged,
  });
  return (
    <Box sx={{ mt: 1 }}>
      <ApiErrorAlert error={exchange.error} sx={{ mb: 1 }} />
      <Stack
        component="form"
        direction={{ xs: 'column', sm: 'row' }}
        spacing={1}
        onSubmit={(event) => {
          event.preventDefault();
          exchange.mutate();
        }}
      >
        <TextField
          label={t('extensionExports.authorizationCode')}
          required
          value={code}
          onChange={(event) => setCode(event.target.value)}
        />
        <TextField
          label={t('extensionExports.redirectUri')}
          required
          type="url"
          value={redirectUri}
          onChange={(event) => setRedirectUri(event.target.value)}
        />
        <Button disabled={busy} type="submit">
          {t('extensionExports.exchangeCode')}
        </Button>
      </Stack>
    </Box>
  );
};

/** Replaces the connection's write-only client secret or refresh token. */
export const ReplaceSecretForm = ({
  busy,
  connection,
  extensionId,
  onReplaced,
}: ConnectionFormProps & { onReplaced: () => Promise<void> }) => {
  const { t } = useTranslation();
  const [secret, setSecret] = useState('');
  const refreshToken =
    connection.grant_type === connectionGrantTypes.refreshToken;
  const rotate = useMutation({
    mutationKey: extensionExportQueryKeys.connectionMutations(
      extensionId,
      connection.connection,
    ),
    mutationFn: () =>
      updateConnection(
        extensionId,
        connection.connection,
        refreshToken ? { refresh_token: secret } : { client_secret: secret },
      ),
    onSuccess: () => {
      setSecret('');
      return onReplaced();
    },
  });
  return (
    <Box sx={{ mt: 1 }}>
      <ApiErrorAlert error={rotate.error} sx={{ mb: 1 }} />
      <Stack
        component="form"
        direction={{ xs: 'column', sm: 'row' }}
        spacing={1}
        onSubmit={(event) => {
          event.preventDefault();
          rotate.mutate();
        }}
      >
        <TextField
          autoComplete="new-password"
          label={
            refreshToken
              ? t('extensionExports.replaceRefreshToken')
              : t('extensionExports.replaceSecret')
          }
          type="password"
          value={secret}
          onChange={(event) => setSecret(event.target.value)}
        />
        <Button disabled={busy || !secret} type="submit">
          {t('extensionExports.replace')}
        </Button>
      </Stack>
    </Box>
  );
};
