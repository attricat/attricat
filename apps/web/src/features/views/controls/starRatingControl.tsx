import {
  FormControl,
  FormHelperText,
  FormLabel,
  IconButton,
  Rating,
  Stack,
  Tooltip,
  Typography,
} from '@mui/material';
import { StarIcon, XIcon } from 'lucide-react';
import { useId } from 'react';
import { useTranslation } from 'react-i18next';
import { focusRing } from '../../../app/theme';
import { EmptyValue } from '../../../components/EmptyValue';
import { FieldHint } from '../../../components/FieldHint';
import { compactIconSize } from '../../../components/iconSizes';
import { attributeLabel } from '../../records/recordDisplay';
import type {
  ValueEditorProps,
  ValueRenderer,
} from '../components/componentTypes';
import { EachValue } from './EachValue';
import {
  parseStarRating,
  STAR_RATING_MAX,
  validateStarRating,
} from './starRating';
import { valueText } from './valueText';

/** Keeps the clear button within the stars' line. */
const CLEAR_BUTTON_PADDING = 0.25;

/** Filled stars in the theme's amber, the rest as faint outlines. */
const starsSx = {
  color: 'warning.main',
  '& .MuiRating-iconEmpty': { color: 'text.disabled' },
  // The focused star, in place of the component's own grey outline.
  '&.Mui-focusVisible .MuiRating-iconActive': focusRing,
} as const;

const filledStar = <StarIcon aria-hidden fill="currentColor" />;
const emptyStar = <StarIcon aria-hidden />;

const useStarLabel = () => {
  const { t } = useTranslation();
  return (value: number) =>
    t('views.starRatingStars', { max: STAR_RATING_MAX, value });
};

/** The rating as a number beside its stars, which are slow to count. */
const RatingNumber = ({ rating }: { rating: number }) => {
  const { t } = useTranslation();
  return (
    <Typography
      aria-hidden
      color="textSecondary"
      sx={{ whiteSpace: 'nowrap' }}
      variant="body2"
    >
      {t('views.starRatingValue', { max: STAR_RATING_MAX, value: rating })}
    </Typography>
  );
};

/**
 * A whole number from 0 to 10 as stars: clicking a star sets that many, and
 * clicking the last filled star again sets 0. An optional rating has a
 * button that unsets it, as 0 is a rating too.
 */
export const StarRatingEditor = ({
  attribute,
  value,
  disabled,
  required,
  error,
  helperText,
  onChange,
}: ValueEditorProps) => {
  const { t } = useTranslation();
  const helpId = useId();
  const starLabel = useStarLabel();
  const label = attributeLabel(attribute);
  const rating = parseStarRating(value);
  const problem = error ?? validateStarRating(value);
  const help = problem ?? (helperText && <FieldHint>{helperText}</FieldHint>);
  const set = value.trim() !== '';
  const change = (next: string) => {
    if (!disabled) onChange(next);
  };
  return (
    <FormControl
      aria-describedby={help ? helpId : undefined}
      component="fieldset"
      disabled={disabled}
      error={Boolean(problem)}
      fullWidth
      required={required}
    >
      <FormLabel component="legend" sx={{ mb: 0.5, p: 0 }}>
        {label}
      </FormLabel>
      <Stack direction="row" spacing={1.5} sx={{ alignItems: 'center' }}>
        <Rating
          disabled={disabled}
          emptyIcon={emptyStar}
          emptyLabelText={starLabel(0)}
          getLabelText={starLabel}
          icon={filledStar}
          max={STAR_RATING_MAX}
          // Choosing the current rating again reports no stars, which is 0.
          onChange={(_, next) => change(String(next ?? 0))}
          sx={starsSx}
          value={rating ?? null}
        />
        {rating !== undefined ? (
          <RatingNumber rating={rating} />
        ) : set ? (
          // A stored value outside the scale stays readable.
          <Typography sx={{ overflowWrap: 'anywhere' }} variant="body2">
            {value}
          </Typography>
        ) : (
          <EmptyValue />
        )}
        {!required && (
          <Tooltip title={t('views.starRatingClear')}>
            <span>
              <IconButton
                aria-label={t('views.starRatingClearFor', { attribute: label })}
                disabled={disabled || !set}
                onClick={() => change('')}
                sx={{ p: CLEAR_BUTTON_PADDING }}
              >
                <XIcon size={compactIconSize} />
              </IconButton>
            </span>
          </Tooltip>
        )}
      </Stack>
      {help && <FormHelperText id={helpId}>{help}</FormHelperText>}
    </FormControl>
  );
};

/** A rating as stars; a value outside the scale is shown as text. */
export const StarRatingValue: ValueRenderer = ({ value }) => {
  const starLabel = useStarLabel();
  return (
    <EachValue
      value={value}
      renderItem={(item) => {
        const rating = parseStarRating(item);
        return rating === undefined ? (
          <Typography sx={{ overflowWrap: 'anywhere' }} variant="body2">
            {valueText(item)}
          </Typography>
        ) : (
          <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
            <Rating
              emptyIcon={emptyStar}
              getLabelText={starLabel}
              icon={filledStar}
              max={STAR_RATING_MAX}
              readOnly
              size="small"
              sx={starsSx}
              value={rating}
            />
            <RatingNumber rating={rating} />
          </Stack>
        );
      }}
    />
  );
};
