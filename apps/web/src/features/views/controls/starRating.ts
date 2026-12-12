import i18n from '../../../i18n';

/** The most stars a rating has; it is a whole number from 0 to this. */
export const STAR_RATING_MAX = 10;

const wholeNumberPattern = /^\d+$/;

/**
 * A stored or typed value as a rating, when it is a whole number within the
 * scale. Anything else stays what it is and is shown as text.
 */
export const parseStarRating = (value: unknown): number | undefined => {
  const rating =
    typeof value === 'number'
      ? value
      : typeof value === 'string' && wholeNumberPattern.test(value.trim())
        ? Number(value)
        : undefined;
  return rating !== undefined &&
    Number.isInteger(rating) &&
    rating >= 0 &&
    rating <= STAR_RATING_MAX
    ? rating
    : undefined;
};

export const validateStarRating = (value: string) =>
  !value.trim() || parseStarRating(value) !== undefined
    ? undefined
    : i18n.t('views.starRatingInvalid', { max: STAR_RATING_MAX });
