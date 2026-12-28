import { IconButton, type IconButtonProps } from '@mui/material';
import { GripVerticalIcon } from 'lucide-react';

/** The handle an item is dragged by. */
export const DragHandle = ({
  dragging,
  handleRef,
  iconSize,
  label,
  sx,
  ...props
}: Pick<IconButtonProps, 'disabled' | 'edge' | 'size'> & {
  dragging: boolean;
  handleRef: ((element: Element | null) => void) | undefined;
  iconSize?: number;
  /** Names the item it drags, for assistive technology. */
  label: string;
  sx?: { mr?: number; my?: number };
}) => (
  <IconButton
    aria-label={label}
    ref={handleRef}
    size="small"
    sx={{ cursor: dragging ? 'grabbing' : 'grab', touchAction: 'none', ...sx }}
    {...props}
  >
    <GripVerticalIcon aria-hidden size={iconSize} />
  </IconButton>
);
