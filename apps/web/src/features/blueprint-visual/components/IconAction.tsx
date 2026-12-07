import { IconButton, Tooltip, type IconButtonProps } from '@mui/material';

/**
 * An icon button named by its tooltip that can be disabled; the tooltip
 * stays on a wrapper, since a disabled button gets no pointer events.
 */
export const IconAction = ({
  label,
  ...props
}: Omit<IconButtonProps, 'aria-label'> & { label: string }) => (
  <Tooltip title={label}>
    <span>
      <IconButton {...props} aria-label={label} />
    </span>
  </Tooltip>
);
