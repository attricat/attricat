import {
  Box,
  CircularProgress,
  Typography,
  type CircularProgressProps,
  type SxProps,
  type Theme,
} from '@mui/material';
import { BoxesIcon } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import motionTokens from '../../design/tokens/motion.json';

// The boot screen in index.html, which AppLoading takes over from, uses the same
// timings: it fades in late so fast loads do not flash it, then pulses.
const appLoadingFadeDelayMs = 300;
const appLoadingFadeMs = motionTokens.duration.gesture;
const appLoadingPulseMs = 1600;
const appLoadingPulseOpacity = 0.45;
// The boot screen draws the icon at 36px inside a 48px box.
const appLoadingIconSize = 36;
const appLoadingIconBoxSize = 48;
const appLoadingFadeAnimation = 'app-loading-in';
const appLoadingPulseAnimation = 'app-loading-pulse';
const appLoadingEasing = `cubic-bezier(${motionTokens.easing.standard.join(', ')})`;

/**
 * Says what is loading; screen readers announce it politely. `delayed` fades
 * it in late, as the app's loading screen does, so fast loads do not flash it.
 */
export const LoadingState = ({
  children,
  delayed = false,
  sx,
}: {
  children: ReactNode;
  delayed?: boolean;
  sx?: SxProps<Theme>;
}) => (
  <Typography
    role="status"
    sx={[
      delayed && {
        [`@keyframes ${appLoadingFadeAnimation}`]: { to: { opacity: 1 } },
        animation: `${appLoadingFadeAnimation} ${appLoadingFadeMs}ms ${appLoadingEasing} ${appLoadingFadeDelayMs}ms forwards`,
        opacity: 0,
        '@media (prefers-reduced-motion: reduce)': {
          animation: `${appLoadingFadeAnimation} 0ms ${appLoadingFadeDelayMs}ms forwards`,
        },
      },
      ...(Array.isArray(sx) ? sx : [sx]),
    ]}
  >
    {children}
  </Typography>
);

/** A centred spinner holding the place of content that is about to appear. */
export const LoadingSpinner = ({
  label,
  size,
  sx,
}: {
  label: string;
  size?: CircularProgressProps['size'];
  sx?: SxProps<Theme>;
}) => (
  <Box
    aria-live="polite"
    role="status"
    sx={[
      { display: 'flex', justifyContent: 'center' },
      ...(Array.isArray(sx) ? sx : [sx]),
    ]}
  >
    <CircularProgress aria-label={label} enableTrackSlot size={size} />
  </Box>
);

/**
 * Fills the window while the app starts or the session loads. It looks like
 * the boot screen in index.html and continues its animations from the page's
 * start, so replacing that screen does not show as a change. `contained` fills
 * the surrounding frame instead of the window.
 */
export const AppLoading = ({ contained = false }: { contained?: boolean }) => {
  const { t } = useTranslation();
  // Both animations run on the page's timeline, as the boot screen's did.
  const [elapsedMs] = useState(() => performance.now());
  return (
    <Box
      aria-live="polite"
      role="status"
      sx={{
        [`@keyframes ${appLoadingFadeAnimation}`]: { to: { opacity: 1 } },
        [`@keyframes ${appLoadingPulseAnimation}`]: {
          '50%': { opacity: appLoadingPulseOpacity },
        },
        alignItems: 'center',
        animation: `${appLoadingFadeAnimation} ${appLoadingFadeMs}ms ${appLoadingEasing} ${appLoadingFadeDelayMs - elapsedMs}ms forwards`,
        bgcolor: contained ? undefined : 'background.default',
        color: 'text.secondary',
        display: 'flex',
        flexDirection: 'column',
        gap: 3,
        height: contained ? undefined : '100dvh',
        justifyContent: 'center',
        opacity: 0,
        '& svg': {
          animation: `${appLoadingPulseAnimation} ${appLoadingPulseMs}ms ease-in-out ${-(elapsedMs % appLoadingPulseMs)}ms infinite`,
          color: 'primary.main',
        },
        '@media (prefers-reduced-motion: reduce)': {
          '&, & svg': { animation: 'none', opacity: 1 },
        },
      }}
    >
      <Box
        sx={{
          alignItems: 'center',
          display: 'flex',
          height: appLoadingIconBoxSize,
          justifyContent: 'center',
          width: appLoadingIconBoxSize,
        }}
      >
        <BoxesIcon aria-hidden size={appLoadingIconSize} />
      </Box>
      <Typography variant="body2">{t('app.loadingAttricat')}</Typography>
    </Box>
  );
};
