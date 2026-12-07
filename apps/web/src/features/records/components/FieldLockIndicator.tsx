import { Box, Tooltip } from '@mui/material';
import { focusRing } from '../../../app/theme';
import { compactIconSize } from '../../../components/iconSizes';
import { FieldLockIcon } from '../../../components/systemIcons';

/**
 * A lock beside a read-only field's label, saying why the field cannot be
 * changed. It takes focus, so keyboard and touch users reach the reason
 * too.
 */
export const FieldLockIndicator = ({ reason }: { reason: string }) => (
  <Tooltip title={reason}>
    <Box
      aria-label={reason}
      component="span"
      role="img"
      sx={{
        borderRadius: 0.5,
        // Amber, as on warning alerts, in its readable foreground shade.
        color: 'warning.foreground',
        display: 'inline-flex',
        flexShrink: 0,
        // Clear of the label, as the diagnostics button's padding keeps it.
        ml: 0.5,
        '&:focus-visible': focusRing,
      }}
      tabIndex={0}
    >
      {/* The size of the diagnostics icon beside it: both glyphs sit
          centred on the same grid, so they share a centre line and stroke. */}
      <FieldLockIcon aria-hidden size={compactIconSize} />
    </Box>
  </Tooltip>
);
