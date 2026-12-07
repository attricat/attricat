import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { parseVisualReusableAttribute } from '../blueprint-visual/blueprintModel';
import { AttributeSettings } from '../blueprint-visual/components/AttributeSettings';
import { EditorSection } from '../blueprint-visual/components/EditorSection';
import { UnreadableDefinitionAlert } from '../blueprint-visual/components/UnreadableDefinitionAlert';
import { useLinkTargetOptions } from '../blueprint-visual/useLinkTargetOptions';

/**
 * Edits a reusable attribute definition through a form instead of YAML,
 * with the same settings as an attribute in the visual blueprint editor.
 * Every change is a small edit of the YAML text.
 */
export const ReusableAttributeVisualEditor = ({
  creating,
  definition,
  onChange,
  onShowYaml,
  readOnly,
  takenCodes,
}: {
  creating: boolean;
  definition: string;
  onChange: (definition: string) => void;
  onShowYaml: () => void;
  readOnly: boolean;
  /** Codes other reusable attributes use, which a new one cannot take. */
  takenCodes: ReadonlySet<string>;
}) => {
  const { t } = useTranslation();
  const parsed = useMemo(
    () => parseVisualReusableAttribute(definition),
    [definition],
  );
  const targetOptions = useLinkTargetOptions();
  if (!('attribute' in parsed))
    return (
      <UnreadableDefinitionAlert
        error={parsed}
        onShowYaml={onShowYaml}
        shapeMessage={t('reusableAttributes.visual.shape')}
      />
    );
  const { attribute } = parsed;
  return (
    <EditorSection
      description={t('reusableAttributes.visual.description')}
      title={t('reusableAttributes.visual.title')}
    >
      <AttributeSettings
        attribute={attribute}
        definition={definition}
        disabled={readOnly}
        onChange={onChange}
        onShowYaml={onShowYaml}
        saved={!creating}
        standalone={{
          codeFollowsLabel: creating,
          facetable: attribute.facetable,
          searchable: attribute.searchable,
          takenCodes,
        }}
        targetOptions={targetOptions}
      />
    </EditorSection>
  );
};
