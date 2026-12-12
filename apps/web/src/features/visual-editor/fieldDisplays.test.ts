import { describe, expect, it } from 'vitest';
import en from '../../i18n/locales/en.json';
import { resolveViewComponent } from '../views/components/registry';
import { VIEW_COMPONENT_VERSION } from '../views/constants';
import { fieldKinds, type FieldKind } from './constants';
import { fieldDisplays } from './layoutBlocks';

const labels: Record<string, string> = en.blueprintVisual.layout.displays;
const valueTypes: Partial<Record<FieldKind, string>> = {
  [fieldKinds.text]: 'string',
  [fieldKinds.integer]: 'integer',
};

describe('field displays offered in the layout editor', () => {
  it.each(Object.entries(fieldDisplays))(
    'offers %s fields registered, labelled display controls',
    (kind, displays) => {
      expect(labels[displays.default]).toBeTruthy();
      for (const [name, id] of Object.entries(displays.controls)) {
        const component = resolveViewComponent({
          id,
          version: VIEW_COMPONENT_VERSION,
        });
        expect(labels[name]).toBeTruthy();
        expect(component?.capabilities).toEqual(['display']);
        expect(component?.value_types).toEqual([valueTypes[kind as FieldKind]]);
        // A display the layout offers must also edit with its own control.
        expect(component?.editComponentId).toBeTruthy();
      }
    },
  );

  it('offers an integer field the star rating', () => {
    expect(fieldDisplays[fieldKinds.integer]?.controls).toEqual({
      starRating: 'attricat.star_rating_display',
    });
  });
});
