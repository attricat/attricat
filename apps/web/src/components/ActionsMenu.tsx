import { Button, Menu, type ButtonProps } from '@mui/material';
import { EllipsisIcon } from 'lucide-react';
import { useId, type MouseEvent, type ReactNode } from 'react';

const defaultButtonProps = {
  color: 'inherit',
  startIcon: <EllipsisIcon />,
} as const satisfies ButtonProps;

/** A small button and the menu of actions it opens below its right edge. */
export const ActionsMenu = ({
  anchor,
  buttonProps = defaultButtonProps,
  children,
  keepMounted,
  label,
  onClose,
  onOpen,
}: {
  /** The button while the menu is open. */
  anchor: HTMLElement | null;
  /** Replaces the quiet look with an ellipsis. */
  buttonProps?: Pick<
    ButtonProps,
    'color' | 'disabled' | 'endIcon' | 'startIcon' | 'variant'
  >;
  children: ReactNode;
  /** Renders the items before the menu first opens. */
  keepMounted?: boolean;
  label: ReactNode;
  onClose: () => void;
  onOpen: (event: MouseEvent<HTMLElement>) => void;
}) => {
  const menuId = useId();
  return (
    <>
      <Button
        {...buttonProps}
        aria-controls={anchor ? menuId : undefined}
        aria-expanded={Boolean(anchor)}
        aria-haspopup="menu"
        onClick={onOpen}
        size="small"
      >
        {label}
      </Button>
      <Menu
        anchorEl={anchor}
        anchorOrigin={{ horizontal: 'right', vertical: 'bottom' }}
        id={menuId}
        keepMounted={keepMounted}
        onClose={onClose}
        open={Boolean(anchor)}
        transformOrigin={{ horizontal: 'right', vertical: 'top' }}
      >
        {children}
      </Menu>
    </>
  );
};
