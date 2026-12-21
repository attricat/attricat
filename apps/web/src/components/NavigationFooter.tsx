import { Divider, List } from '@mui/material';
import { AccountNavigationItem } from './AccountNavigationItem';
import { InboxNavigationItem } from './InboxNavigationItem';
import { SearchNavigationItem } from './SearchNavigationItem';

type NavigationFooterProps = {
  compact: boolean;
  /** Called when an item is chosen, to close whatever holds the footer. */
  onItemClick?: () => void;
  onSignOut?: () => void;
  pathname: string;
};

export const NavigationFooter = ({
  compact,
  onItemClick,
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
      <SearchNavigationItem compact={compact} onClick={onItemClick} />
      <InboxNavigationItem
        compact={compact}
        onClick={onItemClick}
        pathname={pathname}
      />
      <AccountNavigationItem
        compact={compact}
        onProfileClick={() => onItemClick?.()}
        onSignOut={onSignOut}
        pathname={pathname}
      />
    </List>
  </>
);
