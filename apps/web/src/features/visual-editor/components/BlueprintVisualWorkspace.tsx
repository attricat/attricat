import { useMemo, useState, type ReactNode } from 'react';
import { rangeContains, scanYaml } from '../../../components/yamlOutline';
import type { RevealDefinition } from '../../definition-editor/definitionReveal';
import type { DefinitionCheck } from '../../definition-editor/useDefinitionCheck';
import { definitionKeys } from '../constants';
import { attributeRowAttribute } from './AttributeRow';
import { BlueprintVisualEditor } from './BlueprintVisualEditor';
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
}: {
  check: DefinitionCheck<unknown>;
  creating: boolean;
  definition: string;
  onChange: (definition: string) => void;
  onSave: () => void;
  onShowYaml: () => void;
  preview: ReactNode;
  readOnly: boolean;
  savedAttributeCodes?: readonly string[];
  takenBlueprintCodes?: ReadonlySet<string>;
  toolbar: ReactNode;
}) => {
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set());
  // The preview leads to an attribute's declaration; here, to its settings.
  const reveal = useMemo<RevealDefinition>(
    () => (target) => {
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
      setExpanded((current) => new Set([...current, code]));
      // Scroll once its settings have opened.
      requestAnimationFrame(() =>
        document
          .querySelector(`[${attributeRowAttribute}="${CSS.escape(code)}"]`)
          ?.scrollIntoView({ behavior: 'smooth', block: 'nearest' }),
      );
    },
    [definition],
  );

  return (
    <VisualDefinitionWorkspace
      check={check}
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
        savedAttributeCodes={savedAttributeCodes}
        takenBlueprintCodes={takenBlueprintCodes}
      />
    </VisualDefinitionWorkspace>
  );
};
