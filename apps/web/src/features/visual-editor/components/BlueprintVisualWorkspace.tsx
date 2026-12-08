import { useMemo, useState } from 'react';
import { rangeContains, scanYaml } from '../../../components/yamlOutline';
import type { RevealDefinition } from '../../definition-editor/definitionReveal';
import { viewDefinition } from '../../definition-editor/definitionNavigation';
import { definitionKeys, isVisualViewName } from '../constants';
import { blueprintEditorTabs, useBlueprintEditorPlace } from '../editorPlace';
import { eachBlock, layoutKeys, type LayoutPath } from '../layoutModel';
import { parseVisualBlueprint } from '../visualModel';
import { namedViews, viewBlockTypes } from '../../views/schemas';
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
      if (
        !found &&
        block.field === code &&
        (block.type === viewBlockTypes.field ||
          block.type === viewBlockTypes.relationshipList)
      )
        found = block.path;
    });
  return found;
};

/** The visual blueprint editor in its workspace. */
export const BlueprintVisualWorkspace = ({
  check,
  creating,
  definition,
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
      const name = String(shown?.path[1]);
      if (shown && isVisualViewName(name)) {
        setFocused(undefined);
        showView(name);
        return;
      }
      const declared = entries.find(
        ({ path, valueRange }) =>
          path.length === 3 &&
          path[0] === definitionKeys.attributes &&
          path[2] === definitionKeys.code &&
          valueRange !== undefined &&
          rangeContains(target.block, valueRange.start),
      );
      if (typeof declared?.value !== 'string') return;
      const code = declared.value;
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
