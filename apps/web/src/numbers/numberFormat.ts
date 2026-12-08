/**
 * The single entry point for rendering numbers. The API stores and returns
 * plain numbers; the UI renders them in the person's regional format. Use
 * `formatNumber` (or `useNumberFormat` in components), which resolve the
 * locale, instead of `Intl.NumberFormat`, `toFixed` or `String`.
 */
import { activeFormatLocale } from './formatLocale';

/** The most fraction digits `Intl.NumberFormat` keeps. */
const maxFractionDigits = 20;

/** Named presentation styles; add a style here rather than ad-hoc options. */
export const numberStyles = {
  /**
   * A stored value in full, never rounded. Four-digit numbers stay
   * ungrouped, so a year reads 1990 rather than 1,990.
   */
  value: { maximumFractionDigits: maxFractionDigits, useGrouping: 'min2' },
  /** A whole count of things, such as rows or jobs. */
  count: { maximumFractionDigits: 0 },
} as const satisfies Record<string, Intl.NumberFormatOptions>;

export type NumberStyle = keyof typeof numberStyles;

export type NumberFormatOptions = {
  /** Defaults to the person's regional format. */
  locale?: string;
  style?: NumberStyle;
  /** Shows exactly this many fraction digits, over the style's own. */
  precision?: number;
};

const defaultNumberStyle: NumberStyle = 'value';

const formatters = new Map<string, Intl.NumberFormat>();

const formatter = (
  locale: string,
  style: NumberStyle,
  precision: number | undefined,
) => {
  const key = `${locale}\u0000${style}\u0000${precision ?? ''}`;
  let cached = formatters.get(key);
  if (!cached) {
    cached = new Intl.NumberFormat(locale, {
      ...numberStyles[style],
      ...(precision === undefined
        ? {}
        : {
            maximumFractionDigits: precision,
            minimumFractionDigits: precision,
          }),
    });
    formatters.set(key, cached);
  }
  return cached;
};

/**
 * `value` in the regional format. Numbers that are not finite read as
 * JavaScript writes them.
 */
export const formatNumber = (
  value: number,
  { locale, style = defaultNumberStyle, precision }: NumberFormatOptions = {},
) => {
  if (!Number.isFinite(value)) return String(value);
  // Formatting the shortest decimal that names the number keeps 1.1 from
  // reading 1.100000000000000088 in a style that never rounds.
  return formatter(locale ?? activeFormatLocale(), style, precision).format(
    String(value) as Intl.StringNumericLiteral,
  );
};
