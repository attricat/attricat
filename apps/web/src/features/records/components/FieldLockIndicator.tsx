import { Box, Tooltip } from '@mui/material';
import { focusRing } from '../../../app/theme';
import { compactIconSize } from '../../../components/iconSizes';
import { FieldLockIcon } from '../../../components/systemIcons';

/** Between the label's cap height and the 18px icons beside it. */
const fieldLockIconSize = 16;
/** Lucide draws a 2px stroke on a 24px grid. */
const lucideGrid = 24;
const lucideStroke = 2;
/** The stroke the 18px icons beside the label get. */
const iconStrokeWidth = (lucideStroke * compactIconSize) / lucideGrid;
const fieldLockLift = '-1px';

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
      {/* The stroke of the neighbouring 18px icons, so the two read as a
          pair; a lock's weight sits low, so it is lifted to the text's middle. */}
      <FieldLockIcon
        absoluteStrokeWidth
        aria-hidden
        size={fieldLockIconSize}
        strokeWidth={iconStrokeWidth}
        style={{ transform: `translateY(${fieldLockLift})` }}
      />
    </Box>
  </Tooltip>
);
