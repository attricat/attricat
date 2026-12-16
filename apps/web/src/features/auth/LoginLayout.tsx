import { Box, useMediaQuery, useTheme } from '@mui/material';
import { lazy, Suspense, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { BrandIcon } from '../../components/BrandIcon';
import { DocumentationButton } from '../../components/DocumentationButton';
import { LanguageSwitcher } from '../../components/LanguageSwitcher';

// Only wide windows show the hints, so only they download them. Signing in
// works without them, so a failed download leaves their side empty.
const SignInHints = lazy(() =>
  import('./hints/SignInHints').catch(() => ({ default: () => null })),
);

/**
 * Frames every sign-in step, so the hints beside the form stay put while
 * people move between choosing a workspace and entering a password.
 */
export const LoginLayout = ({ children }: { children: ReactNode }) => {
  const { t } = useTranslation();
  const theme = useTheme();
  // Below this, the diagrams would shrink their text too far to read.
  const showHints = useMediaQuery(theme.breakpoints.up('lg'));
  return (
    <Box
      sx={{
        bgcolor: 'background.paper',
        display: 'grid',
        gridTemplateColumns: showHints
          ? 'minmax(0, 2fr) minmax(0, 3fr)'
          : 'minmax(0, 1fr)',
        minHeight: '100dvh',
      }}
    >
      <Box
        sx={{
          display: 'flex',
          flexDirection: 'column',
          gap: 8,
          px: { xs: 4, sm: 8 },
          py: { xs: 4, sm: 6 },
        }}
      >
        <Box
          component="header"
          sx={{
            alignItems: 'center',
            display: 'flex',
            gap: 4,
            justifyContent: 'space-between',
          }}
        >
          <Box aria-label={t('app.attricat')} role="img">
            <BrandIcon variant="wordmark" />
          </Box>
          <LanguageSwitcher />
        </Box>
        <Box
          component="main"
          sx={{
            alignItems: 'center',
            display: 'flex',
            flex: 1,
            flexDirection: 'column',
            justifyContent: 'center',
          }}
        >
          {children}
        </Box>
        <Box component="footer">
          <DocumentationButton />
        </Box>
      </Box>
      {showHints && (
        <Box
          sx={{
            bgcolor: 'background.default',
            borderLeft: 1,
            borderLeftColor: 'divider',
            height: '100dvh',
            position: 'sticky',
            top: 0,
          }}
        >
          <Suspense fallback={null}>
            <SignInHints />
          </Suspense>
        </Box>
      )}
    </Box>
  );
};
