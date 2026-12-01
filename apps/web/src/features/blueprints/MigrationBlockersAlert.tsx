import { Alert, Box } from '@mui/material';
import { useTranslation } from 'react-i18next';
import type { BlueprintMigrationBlocker } from './schemas';

/** Explains why the server refuses to migrate records automatically. */
export const MigrationBlockersAlert = ({
  blockers,
}: {
  blockers: readonly BlueprintMigrationBlocker[];
}) => {
  const { t } = useTranslation();
  const reason = (kind: string) =>
    t(`blueprints.migrationBlockers.${kind}`, {
      defaultValue: t('blueprints.migrationBlockerUnknown'),
    });
  return (
    <Alert severity="info" sx={{ mt: 2 }}>
      {t('blueprints.automaticMigrationUnavailable')}
      {blockers.length > 0 && (
        <Box component="ul" sx={{ mb: 0, mt: 1, pl: 2 }}>
          {blockers.map((blocker) => (
            <li key={`${blocker.kind}:${blocker.attribute_code ?? ''}`}>
              {blocker.attribute_code === null
                ? reason(blocker.kind)
                : t('blueprints.migrationBlockerOnAttribute', {
                    attribute: blocker.attribute_code,
                    reason: reason(blocker.kind),
                  })}
            </li>
          ))}
        </Box>
      )}
    </Alert>
  );
};
