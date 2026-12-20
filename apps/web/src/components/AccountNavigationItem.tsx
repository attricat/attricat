import { useQuery } from '@tanstack/react-query';
import {
  Box,
  Divider,
  MenuList,
  Popover,
  Typography,
  useTheme,
} from '@mui/material';
import { LogOutIcon, MoonIcon, SunIcon } from 'lucide-react';
import { useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useChooseColorMode } from '../app/accountPreferences';
import { useClientConfig, workspaceBillingUrl } from '../app/clientConfig';
import { useDocumentationUrl } from '../app/documentation';
import { capabilities } from '../features/auth/capabilities';
import { useCan } from '../features/auth/useCan';
import {
  accountWorkspacesOptions,
  sessionOptions,
} from '../features/auth/queryOptions';
import { ActionMenuItem, ActionMenuItemContent } from './ActionMenuItem';
import { AnchorMenuItem } from './AnchorMenuItem';
import { CurrentUserAvatar } from './CurrentUserAvatar';
import { profileNavigationItem } from './navigation';
import { NavigationIcon } from './NavigationIcon';
import { NavigationItem } from './NavigationItem';
import { NewTabIcon } from './NewTabIcon';
import { RouterMenuItem } from './RouterLink';
import { isWithinRoute } from './sideNavigationLayout';
import {
  BillingIcon,
  DocumentationIcon,
  SwitchWorkspaceIcon,
} from './systemIcons';
import { SwitchWorkspaceDialog } from '../features/auth/SwitchWorkspaceDialog';
import { userAvatarSizes } from './userAvatars';

const accountMenuMinWidth = 220;

// Beside the rail, and above the item in the drawer, which fills its width.
const menuPlacement = {
  compact: {
    anchorOrigin: { horizontal: 'right', vertical: 'bottom' },
    transformOrigin: { horizontal: 'left', vertical: 'bottom' },
  },
  expanded: {
    anchorOrigin: { horizontal: 'left', vertical: 'top' },
    transformOrigin: { horizontal: 'left', vertical: 'bottom' },
  },
} as const;

/**
 * The signed-in user's item in the navigation footer. It opens a menu that
 * says who is signed in, leads to their profile, the workspace's billing
 * where the deployment bills workspaces, and the documentation, switches between the light and dark themes, and signs out.
 */
export const AccountNavigationItem = ({
  compact,
  onProfileClick,
  onSignOut,
  pathname,
}: {
  compact: boolean;
  onProfileClick?: () => void;
  onSignOut?: () => void;
  pathname: string;
}) => {
  const { t } = useTranslation();
  const account = useQuery(sessionOptions()).data;
  const anchor = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const menuId = useId();
  const close = () => setOpen(false);
  const darkMode = useTheme().palette.mode === 'dark';
  const setColorMode = useChooseColorMode();
  const documentationUrl = useDocumentationUrl();
  const displayName = account?.display_name?.trim();
  const [switching, setSwitching] = useState(false);
  // Asked once the menu first opens; only accounts in several workspaces
  // can switch.
  const workspaces = useQuery({
    ...accountWorkspacesOptions(),
    enabled: open || switching,
  });
  const canSwitch = (workspaces.data?.workspaces.length ?? 0) > 1;
  // Billing is managed outside Attricat, by those who manage the workspace.
  const { config } = useClientConfig();
  const canManageWorkspace = useCan(capabilities.workspaceManage);
  const billingUrl =
    account && canManageWorkspace
      ? workspaceBillingUrl(config, account.workspace_id)
      : null;

  return (
    <Box ref={anchor} sx={{ width: '100%' }}>
      <NavigationItem
        ariaControls={open ? menuId : undefined}
        ariaExpanded={open}
        ariaHasPopup="menu"
        compact={compact}
        icon={
          <CurrentUserAvatar
            fallback={<NavigationIcon icon={profileNavigationItem.icon} />}
            size={userAvatarSizes.inline}
          />
        }
        label={t('navigation.account')}
        onClick={() => setOpen(true)}
        selected={isWithinRoute(pathname, profileNavigationItem.to)}
      />
      <Popover
        {...menuPlacement[compact ? 'compact' : 'expanded']}
        anchorEl={() => anchor.current}
        onClose={close}
        open={open}
        slotProps={{ paper: { sx: { minWidth: accountMenuMinWidth } } }}
      >
        {account && (
          <>
            <Box sx={{ px: 4, py: 2 }}>
              {displayName && (
                <Typography noWrap sx={{ fontWeight: 'fontWeightBold' }}>
                  {displayName}
                </Typography>
              )}
              <Typography color="textSecondary" noWrap variant="body2">
                {account.email}
              </Typography>
            </Box>
            <Divider />
          </>
        )}
        <MenuList
          aria-label={t('navigation.account')}
          autoFocusItem
          id={menuId}
        >
          <RouterMenuItem
            onClick={() => {
              close();
              onProfileClick?.();
            }}
            to={profileNavigationItem.to}
          >
            <ActionMenuItemContent icon={profileNavigationItem.icon}>
              {t(profileNavigationItem.labelKey)}
            </ActionMenuItemContent>
          </RouterMenuItem>
          {canSwitch && (
            <ActionMenuItem
              icon={SwitchWorkspaceIcon}
              onClick={() => {
                close();
                setSwitching(true);
              }}
            >
              {t('auth.switchWorkspace')}
            </ActionMenuItem>
          )}
          {/* Stays open, so the switch can be undone where it was made. */}
          <ActionMenuItem
            icon={darkMode ? SunIcon : MoonIcon}
            onClick={() => setColorMode(darkMode ? 'light' : 'dark')}
          >
            {t(darkMode ? 'navigation.lightMode' : 'navigation.darkMode')}
          </ActionMenuItem>
          <Divider />
          {billingUrl && (
            <AnchorMenuItem
              href={billingUrl}
              onClick={close}
              rel="noopener noreferrer"
              target="_blank"
            >
              <ActionMenuItemContent icon={BillingIcon}>
                {t('navigation.billing')}
              </ActionMenuItemContent>
              <NewTabIcon />
            </AnchorMenuItem>
          )}
          <AnchorMenuItem
            href={documentationUrl('home')}
            onClick={close}
            rel="noopener noreferrer"
            target="_blank"
          >
            <ActionMenuItemContent icon={DocumentationIcon}>
              {t('navigation.documentation')}
            </ActionMenuItemContent>
            <NewTabIcon />
          </AnchorMenuItem>
          <Divider />
          <ActionMenuItem
            icon={LogOutIcon}
            onClick={() => {
              close();
              onSignOut?.();
            }}
          >
            {t('navigation.signOut')}
          </ActionMenuItem>
        </MenuList>
      </Popover>
      {switching && (
        <SwitchWorkspaceDialog onClose={() => setSwitching(false)} />
      )}
    </Box>
  );
};
