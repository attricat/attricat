import {
  useIsMutating,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query';
import { useCallback, useEffect, useRef } from 'react';
import { updatePreferences } from '../features/auth/api';
import { authQueryKeys } from '../features/auth/queryKeys';
import { sessionOptions } from '../features/auth/queryOptions';
import type { UserPreferences } from '../features/auth/schemas';
import i18n, {
  activeLanguage,
  chooseLanguage,
  type SupportedLanguage,
} from '../i18n';
import { useFormatLocalePreference } from '../numbers/formatLocale';
import { useTimeZonePreference } from '../time/activeTimeZone';
import { useColorMode } from './colorMode';
import type { DesignMode } from './theme';

/**
 * Display preferences belong to the account: the server stores them and the
 * session returns them, so they follow the person to every browser. This
 * browser also remembers the language and color mode it last showed, so the
 * sign-in page and the first paint match before the session loads.
 */
const preferencesMutationKey = ['account-preferences'] as const;

/**
 * Saves a change to the account's preferences and puts the returned session
 * in the cache. `quiet` saves show no toast, for switches that already show
 * their effect.
 */
export const useSavePreferences = ({ quiet = false } = {}) => {
  const client = useQueryClient();
  return useMutation({
    mutationKey: preferencesMutationKey,
    mutationFn: (change: Partial<UserPreferences>) => updatePreferences(change),
    onSuccess: (session) =>
      client.setQueryData(authQueryKeys.session(), session),
    ...(quiet && { meta: { toast: false } }),
  });
};

/**
 * Saves a pick already applied in this browser. Nobody is signed in on the
 * sign-in page, and an account another identity provider owns refuses the
 * change; the pick then stays with this browser.
 */
const useSaveApplied = () => {
  const client = useQueryClient();
  const { mutate } = useSavePreferences({ quiet: true });
  return useCallback(
    (change: Partial<UserPreferences>) => {
      if (client.getQueryData(authQueryKeys.session())) mutate(change);
    },
    [client, mutate],
  );
};

/** Shows the app in a language and saves the pick to the account. */
export const useChooseLanguage = () => {
  const save = useSaveApplied();
  return useCallback(
    async (language: SupportedLanguage) => {
      await chooseLanguage(language);
      save({ language });
    },
    [save],
  );
};

/** Switches the color mode and saves the pick to the account. */
export const useChooseColorMode = () => {
  const save = useSaveApplied();
  return useCallback(
    (mode: DesignMode) => {
      useColorMode.getState().setPreference(mode);
      save({ color_mode: mode });
    },
    [save],
  );
};

/**
 * Applies the signed-in account's preferences to this browser. Mount it once
 * for the app. It reads the session the app shell loads and never fetches.
 */
export const useAccountPreferences = () => {
  const session = useQuery({ ...sessionOptions(), enabled: false }).data;
  // A response to an earlier save must not undo a newer pick still saving.
  const saving = useIsMutating({ mutationKey: preferencesMutationKey }) > 0;
  const signedIn = Boolean(session);
  const language = session?.language ?? null;
  const colorMode = session?.color_mode ?? null;
  const formatLocale = session?.format_locale ?? null;

  const timeZone = session?.time_zone ?? null;

  useEffect(() => {
    // Signed out, numbers follow the language and time the browser again.
    useFormatLocalePreference.getState().setPreference(formatLocale);
    useTimeZonePreference.getState().setPreference(timeZone);
  }, [formatLocale, timeZone]);

  // What the account last asked for. Only a change there is applied, so a
  // pick the server refused to save still lasts in this browser.
  const applied = useRef<{
    language?: SupportedLanguage | null;
    colorMode?: DesignMode | null;
  }>({});
  useEffect(() => {
    if (!signedIn) {
      applied.current = {};
      return;
    }
    if (saving) return;
    if (language !== applied.current.language) {
      applied.current.language = language;
      if (language && language !== activeLanguage(i18n.resolvedLanguage))
        void chooseLanguage(language);
    }
    if (colorMode !== applied.current.colorMode) {
      applied.current.colorMode = colorMode;
      if (colorMode && colorMode !== useColorMode.getState().preference)
        useColorMode.getState().setPreference(colorMode);
    }
  }, [colorMode, language, saving, signedIn]);
};
