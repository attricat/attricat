import { useMemo, useState } from 'react';
import { rangeContains, scanYaml } from '../../../components/yamlOutline';
import type { RevealDefinition } from '../../definition-editor/definitionReveal';
import { viewDefinition } from '../../definition-editor/definitionNavigation';
import {
  definitionKeys,
  visualViewNames,
  type VisualViewName,
} from '../constants';
import { blueprintEditorTabs, useBlueprintEditorPlace } from '../editorPlace';
import { attributeRowAttribute } from './AttributeRow';
import { BlueprintVisualEditor } from './BlueprintVisualEditor';
import type { VisualWorkspaceProps } from './DefinitionEditorModes';
import { VisualDefinitionWorkspace } from './VisualDefinitionWorkspace';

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
  const { showView, setTab } = place;
  // The preview leads to an attribute's declaration or a view; here, to
  // the attribute's settings or the view in the Views tab.
  const reveal = useMemo<RevealDefinition>(
    () => (target) => {
      const shown = scanYaml(definition).entries.find(
        ({ path, range }) =>
          path.length === 2 &&
          path[0] === definitionKeys.views &&
          rangeContains(target.block, range.start),
      );
      const name = String(shown?.path[1]);
      if (shown && (visualViewNames as readonly string[]).includes(name)) {
        showView(name as VisualViewName);
        return;
      }
      const declared = scanYaml(definition).entries.find(
        ({ path, valueRange }) =>
          path.length === 3 &&
          path[0] === definitionKeys.attributes &&
          path[2] === definitionKeys.code &&
          valueRange !== undefined &&
          rangeContains(target.block, valueRange.start),
      );
      if (typeof declared?.value !== 'string') return;
      const code = declared.value;
      setTab(blueprintEditorTabs.attributes);
      setExpanded((current) => new Set([...current, code]));
      // Scroll once its settings have opened.
      requestAnimationFrame(() =>
        document
          .querySelector(`[${attributeRowAttribute}="${CSS.escape(code)}"]`)
          ?.scrollIntoView({ behavior: 'smooth', block: 'nearest' }),
      );
    },
    [definition, setTab, showView],
  );
  // The preview shows the view the Views tab edits.
  const cursor =
    place.tab === blueprintEditorTabs.views
      ? viewDefinition(definition, place.view)?.focus.start
      : undefined;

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
        onViewChange={place.setView}
        savedAttributeCodes={savedAttributeCodes}
        tab={place.tab}
        takenBlueprintCodes={takenBlueprintCodes}
        view={place.view}
      />
    </VisualDefinitionWorkspace>
  );
};
