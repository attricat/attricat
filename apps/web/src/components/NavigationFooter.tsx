import { Divider, List } from '@mui/material';
import type { ReactNode } from 'react';
import { AccountNavigationItem } from './AccountNavigationItem';

type NavigationFooterProps = {
  compact: boolean;
  /** Items shown above the account item. */
  leading?: ReactNode;
  onProfileClick: () => void;
  onSignOut?: () => void;
  pathname: string;
};

export const NavigationFooter = ({
  compact,
  leading,
  onProfileClick,
  onSignOut,
  pathname,
}: NavigationFooterProps) => (
  <>
    <Divider />
    <List
      component="div"
      sx={{
        display: compact ? 'flex' : 'block',
        flexDirection: compact ? 'column' : undefined,
        px: compact ? 0.5 : 1,
        py: 1.5,
      }}
    >
      {leading}
      <AccountNavigationItem
        compact={compact}
        onProfileClick={onProfileClick}
        onSignOut={onSignOut}
        pathname={pathname}
      />
    </List>
  </>
);
