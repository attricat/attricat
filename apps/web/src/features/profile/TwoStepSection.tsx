import {
  Alert,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { FormDialog } from '../../components/FormDialog';
import { TwoStepIcon } from '../../components/systemIcons';
import { disableTwoStep, regenerateRecoveryCodes } from '../auth/api';
import { twoStepStatusOptions } from '../auth/queryOptions';
import { authQueryKeys } from '../auth/queryKeys';
import { TwoStepCodeField } from '../auth/SignInSteps';
import { RecoveryCodes, TotpEnrolment } from '../auth/TwoStepEnrolment';
import { ProfileSection } from './ProfileSection';

const dialogs = {
  enrol: 'enrol',
  regenerate: 'regenerate',
  disable: 'disable',
} as const;

type TwoStepDialog = (typeof dialogs)[keyof typeof dialogs];

/** Two-step login for password sign-ins, where the deployment offers it. */
export const TwoStepSection = ({
  passwordAvailable,
}: {
  /** The account signs in with a password, which disabling must prove. */
  passwordAvailable: boolean;
}) => {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const status = useQuery(twoStepStatusOptions());
  const [dialog, setDialog] = useState<TwoStepDialog | null>(null);
  const refresh = () =>
    queryClient.invalidateQueries({ queryKey: authQueryKeys.twoStep() });
  const close = () => {
    setDialog(null);
    void refresh();
  };
  if (!status.data?.available && !status.data?.enabled) return null;
  const {
    enabled,
    recovery_codes_remaining: remaining,
    required,
  } = status.data;
  return (
    <ProfileSection
      description={t('twoStep.profileDescription')}
      icon={TwoStepIcon}
      title={t('twoStep.title')}
    >
      <Stack spacing={3}>
        <Typography>
          {enabled
            ? t('twoStep.enabled', { count: remaining })
            : t('twoStep.disabled')}
        </Typography>
        {enabled && required && (
          <Alert severity="info">{t('twoStep.requiredByWorkspace')}</Alert>
        )}
        <Stack direction="row" spacing={2} sx={{ flexWrap: 'wrap' }} useFlexGap>
          {enabled ? (
            <>
              <Button
                onClick={() => setDialog(dialogs.regenerate)}
                variant="outlined"
              >
                {t('twoStep.newRecoveryCodes')}
              </Button>
              {!required && (
                <Button
                  color="error"
                  onClick={() => setDialog(dialogs.disable)}
                  variant="outlined"
                >
                  {t('twoStep.turnOff')}
                </Button>
              )}
            </>
          ) : (
            <Button onClick={() => setDialog(dialogs.enrol)} variant="outlined">
              {t('twoStep.setUp')}
            </Button>
          )}
        </Stack>
      </Stack>
      {dialog === dialogs.enrol && <EnrolDialog onClose={close} />}
      {dialog === dialogs.regenerate && <RegenerateDialog onClose={close} />}
      {dialog === dialogs.disable && (
        <DisableDialog onClose={close} passwordAvailable={passwordAvailable} />
      )}
    </ProfileSection>
  );
};

/**
 * Sets up two-step login. It can be cancelled until the code is sent: from
 * then on two-step login may be on, and only saving the recovery codes
 * closes it.
 */
const EnrolDialog = ({ onClose }: { onClose: () => void }) => {
  const { t } = useTranslation();
  const [codesShown, setCodesShown] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const closable = !codesShown && !confirming;
  return (
    <Dialog
      fullWidth
      maxWidth="sm"
      onClose={closable ? onClose : undefined}
      open
    >
      <DialogTitle>{t('twoStep.setUpTitle')}</DialogTitle>
      <DialogContent>
        <TotpEnrolment
          onCodesShown={() => setCodesShown(true)}
          onConfirmingChange={setConfirming}
          onEnabled={onClose}
        />
      </DialogContent>
      {!codesShown && (
        <DialogActions>
          <Button disabled={confirming} onClick={onClose}>
            {t('common.cancel')}
          </Button>
        </DialogActions>
      )}
    </Dialog>
  );
};

const RegenerateDialog = ({ onClose }: { onClose: () => void }) => {
  const { t } = useTranslation();
  const [code, setCode] = useState('');
  const regenerate = useMutation({
    meta: { toast: false },
    mutationFn: () => regenerateRecoveryCodes(code.trim()),
  });
  if (regenerate.data)
    return (
      <Dialog fullWidth maxWidth="sm" open>
        <DialogTitle>{t('twoStep.recoveryCodes')}</DialogTitle>
        <DialogContent>
          <RecoveryCodes
            codes={regenerate.data.recovery_codes}
            onDone={onClose}
          />
        </DialogContent>
      </Dialog>
    );
  return (
    <FormDialog
      description={t('twoStep.newRecoveryCodesDescription')}
      error={regenerate.error}
      isPending={regenerate.isPending}
      onClose={onClose}
      onSubmit={() => regenerate.mutate()}
      submitLabel={t('twoStep.newRecoveryCodes')}
      title={t('twoStep.newRecoveryCodes')}
    >
      <Stack sx={{ mt: 2 }}>
        <TwoStepCodeField
          pending={regenerate.isPending}
          onChange={setCode}
          recovery={false}
          value={code}
        />
      </Stack>
    </FormDialog>
  );
};

const DisableDialog = ({
  onClose,
  passwordAvailable,
}: {
  onClose: () => void;
  passwordAvailable: boolean;
}) => {
  const { t } = useTranslation();
  const [code, setCode] = useState('');
  const [password, setPassword] = useState('');
  const disable = useMutation({
    meta: { toast: false },
    mutationFn: () =>
      disableTwoStep(code.trim(), passwordAvailable ? password : undefined),
    onSuccess: onClose,
  });
  return (
    <FormDialog
      description={t('twoStep.turnOffDescription')}
      destructive
      error={disable.error}
      isPending={disable.isPending}
      onClose={onClose}
      onSubmit={() => disable.mutate()}
      submitLabel={t('twoStep.turnOff')}
      title={t('twoStep.turnOffTitle')}
    >
      <Stack spacing={3} sx={{ mt: 2 }}>
        {passwordAvailable && (
          <TextField
            autoComplete="current-password"
            disabled={disable.isPending}
            label={t('profile.currentPassword')}
            onChange={(event) => setPassword(event.target.value)}
            type="password"
            value={password}
          />
        )}
        <TwoStepCodeField
          pending={disable.isPending}
          onChange={setCode}
          recovery={false}
          value={code}
        />
      </Stack>
    </FormDialog>
  );
};
