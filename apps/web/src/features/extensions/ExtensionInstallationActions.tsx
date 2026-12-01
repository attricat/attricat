import { Button, Menu, MenuItem } from '@mui/material';
import { useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  EllipsisIcon,
  PowerIcon,
  PowerOffIcon,
  ShieldAlertIcon,
  Trash2Icon,
  UploadIcon,
} from 'lucide-react';
import {
  ActionMenuItem,
  ActionMenuItemContent,
} from '../../components/ActionMenuItem';
import { extensionArchiveAccept, installationStates } from './constants';
import type {
  ExtensionInstallation,
  ExtensionLifecycleAction,
} from './managementApi';

type ExtensionInstallationActionsProps = {
  busy: boolean;
  installation: ExtensionInstallation;
  onArchiveChosen: (archive: File) => void;
  onLifecycleAction: (action: ExtensionLifecycleAction) => void;
  onRemove: () => void;
};

/**
 * Turns on an installation that is not enabled: the next step after
 * installing it, so it stays beside the heading rather than in the menu.
 */
export const ExtensionEnableButton = ({
  busy,
  onLifecycleAction,
}: Pick<ExtensionInstallationActionsProps, 'busy' | 'onLifecycleAction'>) => {
  const { t } = useTranslation();
  return (
    <Button
      disabled={busy}
      onClick={() => onLifecycleAction('enable')}
      startIcon={<PowerIcon />}
      variant="contained"
    >
      {t('extensions.enable')}
    </Button>
  );
};

/** What an operator can do to an installation, from any tab of its page. */
export const ExtensionInstallationActions = ({
  busy,
  installation,
  onArchiveChosen,
  onLifecycleAction,
  onRemove,
}: ExtensionInstallationActionsProps) => {
  const { t } = useTranslation();
  const menuId = useId();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const archiveInput = useRef<HTMLInputElement>(null);
  const close = () => setAnchor(null);
  const enabled = installation.state === installationStates.enabled;
  const run = (action: () => void) => () => {
    close();
    action();
  };
  return (
    <>
      <Button
        aria-controls={anchor ? menuId : undefined}
        aria-expanded={Boolean(anchor)}
        aria-haspopup="menu"
        color="inherit"
        onClick={(event) => setAnchor(event.currentTarget)}
        size="small"
        startIcon={<EllipsisIcon />}
      >
        {t('extensions.actions')}
      </Button>
      <Menu
        anchorEl={anchor}
        anchorOrigin={{ horizontal: 'right', vertical: 'bottom' }}
        id={menuId}
        onClose={close}
        open={Boolean(anchor)}
        transformOrigin={{ horizontal: 'right', vertical: 'top' }}
      >
        {enabled && (
          <ActionMenuItem
            disabled={busy}
            icon={PowerOffIcon}
            onClick={run(() => onLifecycleAction('disable'))}
          >
            {t('extensions.disable')}
          </ActionMenuItem>
        )}
        {/* The menu stays open while the file picker is, so the input is
            still mounted when the person chooses an archive. Clicking the
            input from the item, not a label, opens it from the keyboard too. */}
        <MenuItem disabled={busy} onClick={() => archiveInput.current?.click()}>
          <ActionMenuItemContent icon={UploadIcon}>
            {t('extensions.upgradeFromArchive')}
          </ActionMenuItemContent>
          <input
            // Its click would reach the item and click it again.
            onClick={(event) => event.stopPropagation()}
            ref={archiveInput}
            accept={extensionArchiveAccept}
            hidden
            onChange={(event) => {
              const archive = event.target.files?.[0];
              event.target.value = '';
              close();
              if (archive) onArchiveChosen(archive);
            }}
            type="file"
          />
        </MenuItem>
        <ActionMenuItem
          disabled={
            busy || installation.state === installationStates.quarantined
          }
          icon={ShieldAlertIcon}
          onClick={run(() => onLifecycleAction('quarantine'))}
          tone="reversal"
        >
          {t('extensions.quarantine')}
        </ActionMenuItem>
        <ActionMenuItem
          disabled={busy}
          icon={Trash2Icon}
          onClick={run(onRemove)}
          tone="destructive"
        >
          {t('extensions.remove')}
        </ActionMenuItem>
      </Menu>
    </>
  );
};
