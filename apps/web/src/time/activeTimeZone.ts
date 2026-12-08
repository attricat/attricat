import { create } from 'zustand';
import { resolveTimeZone } from './instantFormat';

type TimeZoneStore = {
  /** The signed-in account's zone, or `null` to follow the browser. */
  preference: string | null;
  setPreference: (timeZone: string | null) => void;
};

/**
 * The account's preferred zone, mirrored from the session for code outside
 * React. Components read `useTimeZone` instead.
 */
export const useTimeZonePreference = create<TimeZoneStore>((set) => ({
  preference: null,
  setPreference: (preference) => set({ preference }),
}));

/** The zone instants are shown in now, for code outside React. */
export const activeTimeZone = () =>
  resolveTimeZone(useTimeZonePreference.getState().preference);
