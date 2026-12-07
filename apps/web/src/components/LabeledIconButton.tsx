import { IconButton, Tooltip, type IconButtonProps } from '@mui/material';

/**
 * An icon button named by its tooltip, so sighted and screen reader users get
 * the same words. A disabled button gets no pointer events, so one that can be
 * disabled keeps its tooltip on a wrapper.
 */
export const LabeledIconButton = ({
  label,
  disabled,
  ...props
}: Omit<IconButtonProps, 'aria-label'> & { label: string }) => {
  const button = (
    <IconButton {...props} aria-label={label} disabled={disabled} />
  );
  return (
    <Tooltip title={label}>
      {disabled === undefined ? button : <span>{button}</span>}
    </Tooltip>
  );
};
