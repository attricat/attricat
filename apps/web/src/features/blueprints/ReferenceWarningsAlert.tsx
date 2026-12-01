import { Alert, Box, type SxProps, type Theme } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { BlueprintLink } from './BlueprintLink';
import type { ReferenceWarning } from './schemas';

/**
 * The relationships whose record picker a newly published revision no longer
 * fits. Publishing went ahead; those pickers fail until their blueprints are
 * changed to fit it.
 */
export const ReferenceWarningsAlert = ({
  sx,
  version,
  warnings,
}: {
  sx?: SxProps<Theme>;
  /** The published blueprint revision. */
  version: number;
  warnings: readonly ReferenceWarning[] | undefined;
}) => {
  const { t } = useTranslation();
  if (!warnings?.length) return null;
  return (
    <Alert severity="warning" sx={sx}>
      {t('blueprints.referenceWarnings.title', {
        count: warnings.length,
        version,
      })}
      <Box component="ul" sx={{ mb: 0, mt: 0.5, pl: 2.5 }}>
        {warnings.map((warning) => (
          <li
            key={`${warning.blueprint_id}:${warning.attribute_code}:${warning.setting}`}
            title={warning.message}
          >
            <BlueprintLink
              blueprint={{
                id: warning.blueprint_id,
                name: warning.blueprint_name,
              }}
            />
            {' · '}
            <code>{warning.attribute_code}</code>
            {': '}
            {t(`blueprints.referenceWarnings.settings.${warning.setting}`)}
          </li>
        ))}
      </Box>
    </Alert>
  );
};
