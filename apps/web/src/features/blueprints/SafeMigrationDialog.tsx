import { Alert, Box } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import type { BlueprintMigrationImpact } from './schemas';

/**
 * Confirms migrating existing records to the latest published revision,
 * either on request or as the question asked right after publishing it.
 */
export const SafeMigrationDialog = ({
  afterPublish = false,
  error,
  impact,
  isPending,
  onClose,
  onConfirm,
  open,
  sourceVersion,
  targetVersion,
}: {
  /** Asks as the follow-up to a publish, which the user can put off. */
  afterPublish?: boolean;
  error: Error | null;
  impact: BlueprintMigrationImpact | undefined;
  isPending: boolean;
  onClose: () => void;
  onConfirm: () => void;
  open: boolean;
  sourceVersion: number | undefined;
  targetVersion: number | undefined;
}) => {
  const { t } = useTranslation();
  return (
    <ConfirmDialog
      cancelLabel={
        afterPublish ? t('blueprints.migrationOfferDecline') : undefined
      }
      confirmLabel={
        isPending
          ? t('blueprints.startingMigration')
          : t('blueprints.startMigration')
      }
      error={error}
      isPending={isPending}
      maxWidth="sm"
      onClose={onClose}
      onConfirm={onConfirm}
      open={open}
      title={
        afterPublish
          ? t('blueprints.migrationOfferTitle')
          : t('blueprints.migrateCompatibleRecords')
      }
    >
      {afterPublish
        ? t('blueprints.migrationOfferDescription', {
            count: impact?.eligible_records ?? 0,
            target: targetVersion,
          })
        : t('blueprints.migrateCompatibleRecordsDescription', {
            source: sourceVersion,
            target: targetVersion,
          })}
      {impact && !afterPublish && (
        <Box sx={{ mt: 2 }}>
          {t('blueprints.migrationEligibleRecords', {
            count: impact.eligible_records,
          })}
        </Box>
      )}
      {impact && impact.removed_attribute_codes.length > 0 && (
        <Box sx={{ mt: 2 }}>
          {t('blueprints.migrationRemovedValues', {
            values: impact.removed_values,
            affectedRecords: impact.records_with_removed_values,
            attributes: impact.removed_attribute_codes.join(', '),
          })}
        </Box>
      )}
      {impact?.requires_removal_disposition && (
        <Alert severity="warning" sx={{ mt: 2 }}>
          {t('blueprints.archiveRemovedValues')}
        </Alert>
      )}
    </ConfirmDialog>
  );
};
