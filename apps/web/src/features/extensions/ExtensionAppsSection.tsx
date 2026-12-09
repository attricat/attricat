import { Paper, Stack, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { ExtensionAppLinks } from './ExtensionAppLinks';
import { useExtensionApps } from './useExtensionApps';

/** Opens the apps the extension contributes; nothing when it has none. */
export const ExtensionAppsSection = ({
  extensionId,
}: {
  extensionId: string;
}) => {
  const { t } = useTranslation();
  const apps = useExtensionApps(extensionId);
  if (!apps.length) return null;
  return (
    <Paper sx={{ p: 4 }}>
      <Typography component="h2" sx={{ mb: 2 }} variant="h6">
        {t('extensions.apps')}
      </Typography>
      <Stack direction="row" sx={{ flexWrap: 'wrap', gap: 1 }}>
        <ExtensionAppLinks apps={apps} />
      </Stack>
    </Paper>
  );
};
