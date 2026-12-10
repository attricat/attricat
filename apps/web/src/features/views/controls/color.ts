import i18n from '../../../i18n';

/** Only opaque six-digit sRGB hex is safe to use as a swatch fill. */
export const parseColor = (value: unknown): string | undefined =>
  typeof value === 'string' && /^#[0-9a-f]{6}$/i.test(value)
    ? value.toLowerCase()
    : undefined;

// Native color inputs require a valid value, even while the form is unset.
// This is only a picker seed: opening the picker never writes it to the form.
export const COLOR_PICKER_SEED = '#000000';

/**
 * The colour field's swatch, which opens the picker: about one line of text
 * tall, so the field lines up with its label, and still easy to hit.
 */
export const COLOR_SWATCH_SIZE = 24;
/** Keeps the field's edit button within that line too. */
export const COLOR_EDIT_BUTTON_PADDING = 0.25;
export const COLOR_POPOVER_WIDTH = 280;
/** The swatch beside a colour shown as a value. */
export const COLOR_VALUE_SWATCH_SIZE = 20;

export const validateColor = (value: string) =>
  value === '' || parseColor(value) ? undefined : i18n.t('views.colorInvalid');
