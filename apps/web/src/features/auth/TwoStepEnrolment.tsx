import { Alert, Box, Button, Link, Stack, Typography } from '@mui/material';
import { CopyIcon } from 'lucide-react';
import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { monoFontFamily } from '../../app/theme';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { useInitialFocus } from '../../components/initialFocus';
import { useCopyToClipboard } from '../../components/useCopyToClipboard';
import { useExclusiveMutation } from '../../components/useExclusiveMutation';
import { beginTotpEnrolment, confirmTotpEnrolment } from './api';
import { TwoStepCodeField } from './SignInSteps';

/** How many characters of a secret are shown together. */
const secretGroupLength = 4;

/** Splits a secret into groups that are easier to type. */
const groupedSecret = (secret: string) =>
  secret.match(new RegExp(`.{1,${secretGroupLength}}`, 'g'))?.join(' ') ?? '';

/**
 * Recovery codes, shown once. Only digests are kept, so they cannot be
 * shown again.
 */
export const RecoveryCodes = ({
  codes,
  onDone,
}: {
  codes: string[];
  onDone: () => void;
}) => {
  const { t } = useTranslation();
  const copyText = useCopyToClipboard();
  return (
    <Stack spacing={3}>
      <Alert severity="warning">{t('twoStep.recoveryCodesWarning')}</Alert>
      <Box
        aria-label={t('twoStep.recoveryCodes')}
        component="ul"
        sx={{
          display: 'grid',
          fontFamily: monoFontFamily,
          gap: 1,
          gridTemplateColumns: { xs: '1fr', sm: '1fr 1fr' },
          listStyle: 'none',
          m: 0,
          p: 0,
        }}
      >
        {codes.map((code) => (
          <li key={code}>{code}</li>
        ))}
      </Box>
      <Stack direction="row" spacing={2} useFlexGap sx={{ flexWrap: 'wrap' }}>
        <Button
          onClick={() => void copyText(codes.join('\n'))}
          startIcon={<CopyIcon />}
          variant="outlined"
        >
          {t('twoStep.copyRecoveryCodes')}
        </Button>
        <Button onClick={onDone} variant="contained">
          {t('twoStep.savedRecoveryCodes')}
        </Button>
      </Stack>
    </Stack>
  );
};

/**
 * Sets up an authenticator app: a new secret, then a code from the app to
 * prove it was saved, then the recovery codes. `onConfirmingChange` reports
 * while the code is checked, which turns two-step login on, and
 * `onCodesShown` runs when the recovery codes replace the form: from either
 * point on, closing would lose the one-time codes.
 */
export const TotpEnrolment = ({
  onCodesShown,
  onConfirmingChange,
  onEnabled,
}: {
  onCodesShown?: () => void;
  onConfirmingChange?: (confirming: boolean) => void;
  onEnabled: () => void;
}) => {
  const { t } = useTranslation();
  const copyText = useCopyToClipboard();
  const errorId = useId();
  const [code, setCode] = useState('');
  const begin = useExclusiveMutation({
    meta: { toast: false },
    mutationFn: beginTotpEnrolment,
  });
  const confirm = useExclusiveMutation({
    meta: { toast: false },
    mutationFn: (value: string) => confirmTotpEnrolment(value.trim()),
    onError: () => onConfirmingChange?.(false),
    onMutate: () => onConfirmingChange?.(true),
    onSuccess: () => onCodesShown?.(),
  });
  // Focuses the code field once "Set up" has fetched the secret.
  const formRef = useInitialFocus<HTMLFormElement>(begin.data ? '' : null);
  if (confirm.data)
    return (
      <RecoveryCodes codes={confirm.data.recovery_codes} onDone={onEnabled} />
    );
  if (!begin.data)
    return (
      <Stack spacing={3}>
        <Typography>{t('twoStep.setupIntro')}</Typography>
        <ApiErrorAlert error={begin.error} />
        <Box>
          <Button
            disabled={begin.isPending}
            onClick={() => begin.submit()}
            variant="contained"
          >
            {t('twoStep.setUp')}
          </Button>
        </Box>
      </Stack>
    );
  const { otpauth_uri: uri, secret } = begin.data;
  return (
    <Stack
      component="form"
      onSubmit={(event) => {
        event.preventDefault();
        confirm.submit(code);
      }}
      ref={formRef}
      spacing={3}
    >
      <Typography>{t('twoStep.addToApp')}</Typography>
      <Stack
        direction="row"
        spacing={2}
        sx={{ alignItems: 'center', flexWrap: 'wrap' }}
        useFlexGap
      >
        <Typography
          aria-label={t('twoStep.secret')}
          component="code"
          sx={{ fontFamily: monoFontFamily, fontSize: 'h5.fontSize' }}
        >
          {groupedSecret(secret)}
        </Typography>
        <Button
          onClick={() => void copyText(secret)}
          startIcon={<CopyIcon />}
          variant="text"
        >
          {t('twoStep.copySecret')}
        </Button>
      </Stack>
      <Link href={uri}>{t('twoStep.openInApp')}</Link>
      <Typography>{t('twoStep.enterCode')}</Typography>
      <TwoStepCodeField
        error={confirm.error}
        errorId={errorId}
        onChange={setCode}
        pending={confirm.isPending}
        recovery={false}
        value={code}
      />
      <ApiErrorAlert error={confirm.error} id={errorId} />
      <Box>
        <Button disabled={confirm.isPending} type="submit" variant="contained">
          {t('twoStep.turnOn')}
        </Button>
      </Box>
    </Stack>
  );
};
