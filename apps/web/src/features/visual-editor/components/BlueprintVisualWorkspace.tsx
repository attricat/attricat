import { useMemo, useState } from 'react';
import { rangeContains, scanYaml } from '../../../components/yamlOutline';
import type { RevealDefinition } from '../../definition-editor/definitionReveal';
import {
  viewDefinition,
  type DefinitionTarget,
} from '../../definition-editor/definitionNavigation';
import { definitionKeys, isVisualViewName } from '../constants';
import { blueprintEditorTabs, useBlueprintEditorPlace } from '../editorPlace';
import {
  eachBlock,
  layoutKeys,
  placesField,
  type LayoutPath,
} from '../layoutModel';
import { parseVisualBlueprint } from '../visualModel';
import { namedViews } from '../../views/schemas';
import { attributeRowAttribute } from './AttributeRow';
import { BlueprintVisualEditor } from './BlueprintVisualEditor';
import type { VisualWorkspaceProps } from './DefinitionEditorModes';
import { VisualDefinitionWorkspace } from './VisualDefinitionWorkspace';

/** The path of the first layout block that shows attribute `code`. */
const fieldBlockPath = (definition: string, code: string) => {
  const parsed = parseVisualBlueprint(definition);
  const root =
    'blueprint' in parsed ? parsed.blueprint.views.detail : undefined;
  let found: LayoutPath | undefined;
  if (root)
    eachBlock(root, (block) => {
      if (!found && block.field === code && placesField(block))
        found = block.path;
    });
  return found;
};

/** The code of the attribute whose declaration `target` points at. */
const declaredAttributeCode = (
  definition: string,
  target: DefinitionTarget,
): string | undefined => {
  const declared = scanYaml(definition).entries.find(
    ({ path, valueRange }) =>
      path.length === 3 &&
      path[0] === definitionKeys.attributes &&
      path[2] === definitionKeys.code &&
      valueRange !== undefined &&
      rangeContains(target.block, valueRange.start),
  );
  return typeof declared?.value === 'string' ? declared.value : undefined;
};

/** The visual blueprint editor in its workspace. */
export const BlueprintVisualWorkspace = ({
  check,
  creating,
  definition,
  layout,
  onChange,
  onSave,
  onShowYaml,
  preview,
  readOnly,
  savedAttributeCodes,
  takenBlueprintCodes,
  toolbar,
}: VisualWorkspaceProps & {
  creating: boolean;
  definition: string;
  onChange: (definition: string) => void;
  readOnly: boolean;
  savedAttributeCodes?: readonly string[];
  takenBlueprintCodes?: ReadonlySet<string>;
}) => {
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set());
  const place = useBlueprintEditorPlace();
  // The block of the record page layout being set up, if any.
  const [focused, setFocused] = useState<LayoutPath>();
  const { showView, setTab } = place;
  // The preview leads to an attribute's declaration or a view; here, to
  // the attribute's settings or the view in the Views tab.
  const reveal = useMemo<RevealDefinition>(
    () => (target) => {
      const { entries } = scanYaml(definition);
      const shown = entries.find(
        ({ path, range }) =>
          path.length === 2 &&
          path[0] === definitionKeys.views &&
          rangeContains(target.block, range.start),
      );
      const name = shown && String(shown.path[1]);
      if (name && isVisualViewName(name)) {
        setFocused(undefined);
        showView(name);
        return;
      }
      const code = declaredAttributeCode(definition, target);
      if (code === undefined) return;
      // On the record page layout, a field leads to the block showing it.
      if (
        place.tab === blueprintEditorTabs.views &&
        place.view === namedViews.detail
      ) {
        const shown = fieldBlockPath(definition, code);
        if (shown) {
          setFocused(shown);
          return;
        }
      }
      setTab(blueprintEditorTabs.attributes);
      setExpanded((current) => new Set([...current, code]));
      // Scroll once its settings have opened.
      requestAnimationFrame(() =>
        document
          .querySelector(`[${attributeRowAttribute}="${CSS.escape(code)}"]`)
          ?.scrollIntoView({ behavior: 'smooth', block: 'nearest' }),
      );
    },
    [definition, place.tab, place.view, setTab, showView],
  );
  // A second click in the preview lets go of the field: its layout block, or
  // the settings it opened.
  const deselect = useMemo<RevealDefinition>(
    () => (target) => {
      setFocused(undefined);
      const code = declaredAttributeCode(definition, target);
      if (code === undefined) return;
      setExpanded((current) => {
        if (!current.has(code)) return current;
        const next = new Set(current);
        next.delete(code);
        return next;
      });
    },
    [definition],
  );
  // The preview shows the view the Views tab edits, at the block being set
  // up in the record page layout.
  const cursor = useMemo(() => {
    if (place.tab !== blueprintEditorTabs.views) return undefined;
    if (focused && place.view === namedViews.detail) {
      const outline = scanYaml(definition);
      const block = [definitionKeys.views, namedViews.detail, ...focused];
      const offset =
        outline.entryAt([...block, layoutKeys.field])?.valueRange?.start ??
        outline.rangeOf(block)?.start;
      if (offset !== undefined) return offset;
    }
    return viewDefinition(definition, place.view)?.focus.start;
  }, [definition, focused, place.tab, place.view]);

  return (
    <VisualDefinitionWorkspace
      check={check}
      cursor={cursor}
      deselect={deselect}
      layout={layout}
      onSave={onSave}
      onShowYaml={onShowYaml}
      preview={preview}
      reveal={reveal}
      toolbar={toolbar}
    >
      <BlueprintVisualEditor
        creating={creating}
        definition={definition}
        onChange={onChange}
        onShowYaml={onShowYaml}
        readOnly={readOnly}
        expanded={expanded}
        onExpandedChange={setExpanded}
        onTabChange={place.setTab}
        focusedBlock={focused}
        onFocusBlock={setFocused}
        onViewChange={(view) => {
          setFocused(undefined);
          place.setView(view);
        }}
        savedAttributeCodes={savedAttributeCodes}
        tab={place.tab}
        takenBlueprintCodes={takenBlueprintCodes}
        view={place.view}
      />
    </VisualDefinitionWorkspace>
  );
};
