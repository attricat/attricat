import { useCallback, useMemo, useState } from 'react';
import { z } from 'zod';
import {
  readStoredJson,
  storageAreas,
  writeStoredJson,
} from '../../components/browserStorage';
import { visualViewNames, type VisualViewName } from './constants';
import { viewBlockTypes } from '../views/schemas';

/** The tabs of the visual blueprint editor. */
export const blueprintEditorTabs = {
  attributes: 'attributes',
  views: 'views',
} as const;
export type BlueprintEditorTab =
  (typeof blueprintEditorTabs)[keyof typeof blueprintEditorTabs];

/** Where the tab and view last chosen are kept, for every blueprint. */
const editorPlaceStorageKey = 'attricat.blueprint-visual-editor-place';

const placeSchema = z.object({
  tab: z.enum(blueprintEditorTabs),
  view: z.enum(visualViewNames),
});
export type BlueprintEditorPlace = z.infer<typeof placeSchema>;

const initialPlace: BlueprintEditorPlace = {
  tab: blueprintEditorTabs.attributes,
  view: viewBlockTypes.dropdownOption,
};

/**
 * The tab and view the visual blueprint editor shows, kept across visits
 * like the choice between the visual editor and YAML.
 */
export const useBlueprintEditorPlace = () => {
  const [place, setPlace] = useState<BlueprintEditorPlace>(
    () =>
      readStoredJson(storageAreas.local, editorPlaceStorageKey, placeSchema) ??
      initialPlace,
  );
  const update = useCallback((change: Partial<BlueprintEditorPlace>) => {
    setPlace((current) => ({ ...current, ...change }));
    writeStoredJson(storageAreas.local, editorPlaceStorageKey, {
      ...(readStoredJson(
        storageAreas.local,
        editorPlaceStorageKey,
        placeSchema,
      ) ?? initialPlace),
      ...change,
    });
  }, []);
  const actions = useMemo(
    () => ({
      setTab: (tab: BlueprintEditorTab) => update({ tab }),
      setView: (view: VisualViewName) => update({ view }),
      /** Shows a view in the Views tab. */
      showView: (view: VisualViewName) =>
        update({ tab: blueprintEditorTabs.views, view }),
    }),
    [update],
  );
  return { ...place, ...actions };
};
