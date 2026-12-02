import { LinearProgress } from '@mui/material';
import { useRouterState, type AnyRouter } from '@tanstack/react-router';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';

/** Navigations that finish sooner show no bar, so it does not flash. */
const navigationProgressDelayMs = 200;

/**
 * A bar across the top of the window while the page being opened loads its
 * code or data. The router keeps showing the page being left until then, so
 * without it a slow navigation looks like a click that did nothing.
 */
export const NavigationProgress = ({ router }: { router: AnyRouter }) => {
  const { t } = useTranslation();
  const pending = useRouterState({
    router,
    select: (state) => state.status === 'pending',
  });
  const [shown, setShown] = useState(false);
  useEffect(() => {
    if (!pending) return;
    const timer = setTimeout(() => setShown(true), navigationProgressDelayMs);
    return () => {
      clearTimeout(timer);
      setShown(false);
    };
  }, [pending]);
  if (!pending || !shown) return null;
  return (
    <LinearProgress
      aria-label={t('app.loadingPage')}
      sx={{
        insetInline: 0,
        position: 'fixed',
        top: 0,
        zIndex: (theme) => theme.zIndex.tooltip + 1,
      }}
    />
  );
};
