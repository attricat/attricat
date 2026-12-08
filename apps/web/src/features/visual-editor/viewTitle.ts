import type { TFunction } from 'i18next';
import { isVisualViewName, type VisualViewName } from './constants';

/** What the Views tab says about each view. */
export const viewTexts = {
  title: 'title',
  description: 'description',
  /** What the app does while the view is not set up. */
  fallback: 'fallback',
} as const;
type ViewText = (typeof viewTexts)[keyof typeof viewTexts];

/** The translation key of something said about view `name`. */
export const viewText = (name: VisualViewName, text: ViewText) =>
  `blueprintVisual.views.byName.${name}.${text}`;

/** What a view is called on screen: its title if known, otherwise its name. */
export const viewTitle = (t: TFunction, name: string) =>
  isVisualViewName(name) ? t(viewText(name, viewTexts.title)) : name;
