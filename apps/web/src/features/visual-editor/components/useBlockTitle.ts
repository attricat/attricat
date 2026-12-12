import { useTranslation } from 'react-i18next';
import { lexiconText } from '../../lexicon/lexicon';
import { viewBlockTypes } from '../../views/schemas';
import { attributeLabel } from '../../records/recordDisplay';
import { recordHeadingComponentId } from '../../views/components/blocks/RecordHeadingDefinition';
import { blockTypeLabelKey } from '../layoutBlocks';
import type { LayoutBlock } from '../layoutModel';
import { useLayoutEditor } from './layoutEditorContext';

/** The name of a block type, or the type itself if it has none. */
export const useBlockTypeName = () => {
  const { t } = useTranslation();
  return (type: string) => t(blockTypeLabelKey(type), { defaultValue: type });
};

/** The label a new tab or accordion section starts with. */
export const useNewGroupLabel = () => {
  const { t } = useTranslation();
  return (type: string) =>
    type === viewBlockTypes.tabs
      ? t('blueprintVisual.layout.newTab')
      : t('blueprintVisual.layout.newSection');
};

/** The name a block is shown by. */
export const useBlockTitle = () => {
  const { t } = useTranslation();
  const typeName = useBlockTypeName();
  const { attributes } = useLayoutEditor();
  return (block: LayoutBlock) => {
    if (block.field !== undefined) {
      const attribute = attributes.get(block.field);
      return attribute ? attributeLabel(attribute) : block.field;
    }
    if (block.component === recordHeadingComponentId)
      return t('blueprintVisual.layout.recordHeading');
    if (block.text) return lexiconText(block.text);
    if (block.label) return lexiconText(block.label);
    return typeName(block.type);
  };
};
