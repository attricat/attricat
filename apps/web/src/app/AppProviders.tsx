import { useActiveLanguage } from '../i18n/useActiveLanguage';
import {
  CssBaseline,
  ThemeProvider,
  createTheme,
  useMediaQuery,
} from '@mui/material';
import { plPL, type Localization } from '@mui/material/locale';
import { RouterProvider } from '@tanstack/react-router';
import { LucideProvider } from 'lucide-react';
import { Suspense, useEffect, useMemo } from 'react';
import { NavigationProgress } from '../components/NavigationProgress';
import { ToastProvider } from '../components/ToastProvider';
import { inspectorEnabled } from '../features/inspector/enabled';
import { router } from './router';
import { makeTheme } from './theme';
import { useColorMode } from './colorMode';
import { useAccountPreferences } from './accountPreferences';
import { type SupportedLanguage } from '../i18n';
import { lazyComponent } from '../components/lazyComponent';

/** MUI's built-in component strings per language; English is MUI's default. */
const muiLocales: Record<SupportedLanguage, Localization | undefined> = {
  en: undefined,
  pl: plPL,
};

// LucideProvider types size as a number but forwards it to the SVG width and
// height, so icons can follow their MUI container font size like SvgIcon.
const lucideIconSize = '1em' as unknown as number;

// Loaded on demand so browsers that never enable it do not download it.
const Inspector = lazyComponent(
  () => import('../features/inspector/Inspector'),
  'Inspector',
);

export const AppProviders = () => {
  useAccountPreferences();
  const language = useActiveLanguage();
  const prefersDark = useMediaQuery('(prefers-color-scheme: dark)');
  const preference = useColorMode((state) => state.preference);
  const mode = preference ?? (prefersDark ? 'dark' : 'light');
  const localizedTheme = useMemo(() => {
    const locale = muiLocales[language];
    return locale ? createTheme(makeTheme(mode), locale) : makeTheme(mode);
  }, [language, mode]);

  useEffect(() => {
    document.documentElement.lang = language;
    document.documentElement.style.colorScheme = mode;
  }, [language, mode]);

  return (
    <ThemeProvider theme={localizedTheme}>
      <CssBaseline />
      <LucideProvider size={lucideIconSize}>
        <ToastProvider>
          <NavigationProgress router={router} />
          <RouterProvider router={router} />
          {inspectorEnabled && (
            <Suspense fallback={null}>
              <Inspector />
            </Suspense>
          )}
        </ToastProvider>
      </LucideProvider>
    </ThemeProvider>
  );
};
