export const defaultStaleAfterDays = 90;
export const staleAfterDayOptions = [30, 90, 180, 365] as const;
export const minimumStaleAfterDays = 1;
export const maximumStaleAfterDays = 3_650;
export const dataHealthStaleTime = 30_000;

/** Translation keys of the age bands the API reports, by its label. */
export const freshnessBandTranslationKeys: Record<string, string> = {
  '0-29 days': 'dataHealth.freshnessBands.upTo29Days',
  '30-89 days': 'dataHealth.freshnessBands.from30To89Days',
  '90-179 days': 'dataHealth.freshnessBands.from90To179Days',
  '180+ days': 'dataHealth.freshnessBands.from180Days',
};

export const customThresholdValue = 'custom';
export const staleAfterSelectMinWidth = 160;
export const customThresholdInputWidth = 110;
export const summaryCardMinWidth = 190;
