import { Alert, Tooltip, type SxProps, type Theme } from '@mui/material';
import { BanIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { StatusChip } from '../../components/StatusChip';
import { formatList } from '../../i18n/listFormat';
import {
  extensionNotAllowed,
  useExtensionAllowlist,
} from './useExtensionAllowlist';

/**
 * Tells administrators which extensions the operator allows, so a refused
 * install or a stopped extension is not a mystery. Shows nothing without an
 * allowlist.
 */
export const ExtensionAllowlistAlert = ({ sx }: { sx?: SxProps<Theme> }) => {
  const { t } = useTranslation();
  const allowlist = useExtensionAllowlist();
  if (!allowlist) return null;
  return (
    <Alert severity="info" sx={sx}>
      {allowlist.length === 0
        ? t('extensions.allowlist.none')
        : t('extensions.allowlist.some', {
            extensions: formatList(allowlist),
          })}
    </Alert>
  );
};

/** Marks an installed extension the allowlist leaves out, and so stopped. */
export const ExtensionNotAllowedChip = ({
  extensionId,
}: {
  extensionId: string;
}) => {
  const { t } = useTranslation();
  const allowlist = useExtensionAllowlist();
  if (!extensionNotAllowed(allowlist, extensionId)) return null;
  return (
    <Tooltip title={t('extensions.allowlist.stoppedDescription')}>
      <span>
        <StatusChip
          label={t('extensions.allowlist.notAllowed')}
          size="small"
          style={{ color: 'warning', icon: BanIcon }}
        />
      </span>
    </Tooltip>
  );
};

/**
 * Explains, on an installed extension's page, that the allowlist stops it,
 * for people who cannot hover the chip's tooltip.
 */
export const ExtensionNotAllowedAlert = ({
  extensionId,
  sx,
}: {
  extensionId: string;
  sx?: SxProps<Theme>;
}) => {
  const { t } = useTranslation();
  const allowlist = useExtensionAllowlist();
  if (!extensionNotAllowed(allowlist, extensionId)) return null;
  return (
    <Alert severity="warning" sx={sx}>
      {t('extensions.allowlist.stoppedDescription')}
    </Alert>
  );
};
