import {
  Button,
  List,
  ListItemButton,
  ListItemText,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import { type ReactNode, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { useExclusiveMutation } from '../../components/useExclusiveMutation';
import { ApiRequestError } from '../../api/request';
import type { ApiErrorCode } from '../../api/errors';
import { chooseSignInWorkspace, submitTwoStepCode } from './api';
import { LoginShell, LoginTitle } from './LoginShell';
import {
  type AccountWorkspace,
  type PendingSignIn,
  type SignInResult,
  signInSteps,
} from './schemas';
import { SingleSignOnButton } from './SingleSignOnButton';
import { useFinishSignIn } from './useSignIn';

/** The sign-in ran out of time or tries; it starts over at the password. */
const signInExpiredCode = 'sign_in_expired' satisfies ApiErrorCode;

const isSignInExpired = (error: unknown) =>
  error instanceof ApiRequestError && error.code === signInExpiredCode;

/** The step after the password that a sign-in waits for. */
export const PendingSignInStep = ({
  onRestart,
  onResult,
  pending,
}: {
  onRestart: () => void;
  onResult: (result: SignInResult) => Promise<void>;
  pending: PendingSignIn;
}) =>
  pending.sign_in_step === signInSteps.twoStep ? (
    <TwoStepCodeStep
      onRestart={onRestart}
      onResult={onResult}
      ticket={pending.ticket}
    />
  ) : (
    <WorkspaceChoiceStep
      onRestart={onRestart}
      ticket={pending.ticket}
      workspaces={pending.workspaces}
    />
  );

/** Starts the sign-in over, offered once its ticket is spent. */
const RestartButton = ({ onRestart }: { onRestart: () => void }) => {
  const { t } = useTranslation();
  return (
    <Button onClick={onRestart} variant="text">
      {t('auth.startOver')}
    </Button>
  );
};

/** One code field, for an authenticator code or a recovery code. */
export const TwoStepCodeField = ({
  disabled,
  onChange,
  recovery,
  value,
}: {
  disabled?: boolean;
  onChange: (value: string) => void;
  recovery: boolean;
  value: string;
}) => {
  const { t } = useTranslation();
  return (
    <TextField
      autoComplete="one-time-code"
      disabled={disabled}
      label={t(recovery ? 'twoStep.recoveryCode' : 'twoStep.code')}
      onChange={(event) => onChange(event.target.value)}
      slotProps={{
        htmlInput: {
          autoCapitalize: 'none',
          inputMode: recovery ? 'text' : 'numeric',
          spellCheck: false,
        },
      }}
      value={value}
    />
  );
};

/** The code check a two-step form runs, as `useExclusiveMutation` gives it. */
type TwoStepVerification = {
  error: Error | null;
  isPending: boolean;
  submit: (code: string) => void;
};

/**
 * Asks for an authenticator code, or a recovery code instead. `locked`
 * stops further tries; `children` adds actions below the form's own.
 */
export const TwoStepCodeForm = ({
  children,
  locked = false,
  verify,
}: {
  children?: ReactNode;
  locked?: boolean;
  verify: TwoStepVerification;
}) => {
  const { t } = useTranslation();
  const [code, setCode] = useState('');
  const [recovery, setRecovery] = useState(false);
  return (
    <LoginShell onSubmit={() => verify.submit(code)}>
      <LoginTitle>{t('twoStep.signInTitle')}</LoginTitle>
      <Typography>
        {t(recovery ? 'twoStep.recoveryPrompt' : 'twoStep.codePrompt')}
      </Typography>
      <TwoStepCodeField
        disabled={verify.isPending || locked}
        onChange={setCode}
        recovery={recovery}
        value={code}
      />
      <ApiErrorAlert error={verify.error} />
      {!locked && (
        <>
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
            {t(
              recovery ? 'twoStep.useAuthenticator' : 'twoStep.useRecoveryCode',
            )}
          </Button>
        </>
      )}
      {children}
    </LoginShell>
  );
};

const TwoStepCodeStep = ({
  onRestart,
  onResult,
  ticket,
}: {
  onRestart: () => void;
  onResult: (result: SignInResult) => Promise<void>;
  ticket: string;
}) => {
  const verify = useExclusiveMutation({
    meta: { toast: false },
    mutationFn: async (value: string) =>
      onResult(await submitTwoStepCode(ticket, value.trim())),
  });
  const expired = isSignInExpired(verify.error);
  return (
    <TwoStepCodeForm locked={expired} verify={verify}>
      {expired && <RestartButton onRestart={onRestart} />}
    </TwoStepCodeForm>
  );
};

const WorkspaceChoiceStep = ({
  onRestart,
  ticket,
  workspaces,
}: {
  onRestart: () => void;
  ticket: string;
  workspaces: AccountWorkspace[];
}) => {
  const { t } = useTranslation();
  const finish = useFinishSignIn();
  const choose = useExclusiveMutation({
    meta: { toast: false },
    mutationFn: async (workspaceId: string) =>
      finish(await chooseSignInWorkspace(ticket, workspaceId)),
  });
  const expired = isSignInExpired(choose.error);
  const withPassword = workspaces.filter(
    ({ password_allowed }) => password_allowed,
  );
  const throughProvider = workspaces.filter(
    ({ password_allowed, oidc }) => !password_allowed && oidc,
  );
  return (
    <LoginShell onSubmit={() => undefined}>
      <LoginTitle>{t('auth.chooseWorkspace')}</LoginTitle>
      <Typography>{t('auth.chooseWorkspacePrompt')}</Typography>
      {withPassword.length > 0 && (
        <List
          aria-label={t('auth.chooseWorkspace')}
          disablePadding
          sx={{ border: 1, borderColor: 'divider', borderRadius: 1 }}
        >
          {withPassword.map((workspace) => (
            <ListItemButton
              disabled={choose.isPending || expired}
              divider
              key={workspace.id}
              onClick={() => choose.submit(workspace.id)}
            >
              <ListItemText
                primary={workspace.name}
                secondary={workspace.login_identifier}
                slotProps={{ primary: { sx: { overflowWrap: 'anywhere' } } }}
              />
            </ListItemButton>
          ))}
        </List>
      )}
      {throughProvider.length > 0 && (
        <Stack spacing={2}>
          <Typography color="textSecondary" variant="body2">
            {t('auth.chooseWorkspaceProvider')}
          </Typography>
          {throughProvider.map((workspace) => (
            <Stack key={workspace.id} spacing={1}>
              <Typography sx={{ overflowWrap: 'anywhere' }}>
                {workspace.name}
              </Typography>
              <SingleSignOnButton
                displayName={workspace.oidc?.display_name ?? ''}
                loginIdentifier={workspace.login_identifier}
              />
            </Stack>
          ))}
        </Stack>
      )}
      <ApiErrorAlert error={choose.error} />
      {expired && <RestartButton onRestart={onRestart} />}
    </LoginShell>
  );
};
