import { Alert, Box, Button } from '@mui/material';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useCanOn } from '../../auth/useCan';
import type { StatusTransitionAccess } from '../api';
import { allowedStatusTargets } from '../fieldLocks';
import { statusOptionLabel, type StatusLock } from '../status';
import { UnlockStatusDialog } from './UnlockStatusDialog';
import { capabilities, accessTargetKinds } from '../../auth/capabilities';
import { statusCoverageAll } from '../constants';
import { captionIconSize } from '../../../components/iconSizes';
import { FieldLockIcon } from '../../../components/systemIcons';

type StatusLockNoticeProps = {
  locks: readonly StatusLock[];
  /** Server-evaluated access to edges leaving the saved statuses. */
  transitions: readonly StatusTransitionAccess[];
  recordId: string;
  contextId: string | null;
  /** The record version an unlock is checked against, once it is loaded. */
  updatedAt?: string;
};

/**
 * One slim line per status lock with the Unlock action, for owners and
 * administrators, who can unlock outside the declared transitions. Each
 * locked field explains its own lock beside its label, so others see no
 * notice.
 */
export const StatusLockNotice = ({
  locks,
  transitions,
  recordId,
  contextId,
  updatedAt,
}: StatusLockNoticeProps) => {
  const { t } = useTranslation();
  const canUnlock =
    useCanOn(capabilities.recordsUnlock, accessTargetKinds.record, recordId) &&
    updatedAt !== undefined;
  const [unlocking, setUnlocking] = useState<string>();
  if (locks.length === 0 || !canUnlock) return null;
  const unlockingLock = locks.find((lock) => lock.attribute.code === unlocking);

  return (
    <>
      {locks.map((lock) => (
        <Alert
          action={
            <Button
              color="inherit"
              onClick={() => setUnlocking(lock.attribute.code)}
              size="small"
            >
              {t('records.statusLock.unlockAction')}
            </Button>
          }
          icon={<FieldLockIcon size={captionIconSize} />}
          key={lock.attribute.code}
          severity="info"
          // One line, as dense as the field locks it summarises.
          sx={{
            alignItems: 'center',
            mb: 2,
            py: 0,
            '& .MuiAlert-icon, & .MuiAlert-action': { py: 0 },
            // Amber, like the locks beside the fields it covers.
            '& .MuiAlert-icon': { color: 'warning.foreground' },
          }}
        >
          <Box component="span">
            {t(
              lock.option.lock === statusCoverageAll
                ? 'records.statusLock.summaryAll'
                : 'records.statusLock.summarySome',
              { status: statusOptionLabel(lock.option) },
            )}
          </Box>
        </Alert>
      ))}
      {unlockingLock && updatedAt && (
        <UnlockStatusDialog
          contextId={contextId}
          lock={unlockingLock}
          onClose={() => setUnlocking(undefined)}
          recordId={recordId}
          suggested={allowedStatusTargets(unlockingLock, transitions)[0]}
          updatedAt={updatedAt}
        />
      )}
    </>
  );
};
