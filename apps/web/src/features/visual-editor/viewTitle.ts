import type { TFunction } from 'i18next';
import { isVisualViewName, type VisualViewName } from './constants';

/** The translation key of something said about view `name`. */
export const viewText = (name: VisualViewName, text: string) =>
  `blueprintVisual.views.byName.${name}.${text}`;

/** What a view is called on screen: its title if known, otherwise its name. */
export const viewTitle = (t: TFunction, name: string) =>
  isVisualViewName(name) ? t(viewText(name, 'title')) : name;
