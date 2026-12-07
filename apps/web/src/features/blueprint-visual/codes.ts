import type { ChoiceOption } from './blueprintModel';
import { fallbackCode, maxDerivedCodeLength } from './constants';

/** Letters that Unicode normalization does not split into a base letter. */
const transliterations: Record<string, string> = {
  ß: 'ss',
  æ: 'ae',
  đ: 'd',
  ł: 'l',
  ø: 'o',
  œ: 'oe',
};

/**
 * A code for `label`: lowercase ASCII letters, digits and underscores,
 * without lexicon braces, such as `unit_price` for "Unit price".
 */
export const codeFromLabel = (label: string) => {
  const ascii = label
    .replace(/\{\{|\}\}/g, ' ')
    .toLowerCase()
    .replace(/[ßæđłøœ]/g, (letter) => transliterations[letter] ?? letter)
    .normalize('NFD')
    .replace(/\p{M}/gu, '');
  const code = ascii
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, maxDerivedCodeLength)
    .replace(/_+$/, '');
  return code || fallbackCode;
};

/** `code`, or `code_2`, `code_3`, … when `taken` already has it. */
export const unusedCode = (code: string, taken: ReadonlySet<string>) => {
  let candidate = code;
  for (let suffix = 2; taken.has(candidate); suffix += 1)
    candidate = `${code}_${suffix}`;
  return candidate;
};

/** A new option, stored under a code derived from its label. */
export const newChoiceOption = (
  label: string,
  options: readonly ChoiceOption[],
): ChoiceOption => ({
  code: unusedCode(
    codeFromLabel(label),
    new Set(options.map(({ code }) => code)),
  ),
  label,
});
