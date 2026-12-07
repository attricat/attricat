import { useTranslation } from 'react-i18next';
import { lexiconText } from '../../lexicon/lexicon';
import { attributeLabel } from '../../records/recordDisplay';
import { recordHeadingComponent } from '../layoutEdits';
import { blockTypeLabelKey } from '../layoutBlocks';
import type { LayoutBlock } from '../layoutModel';
import { useLayoutEditor } from './layoutEditorContext';

/** The name a block is shown by. */
export const useBlockTitle = () => {
  const { t } = useTranslation();
  const { attributes } = useLayoutEditor();
  return (block: LayoutBlock) => {
    if (block.field !== undefined) {
      const attribute = attributes.get(block.field);
      return attribute ? attributeLabel(attribute) : block.field;
    }
    if (block.component === recordHeadingComponent)
      return t('blueprintVisual.layout.recordHeading');
    if (block.text) return lexiconText(block.text);
    if (block.label) return lexiconText(block.label);
    return t(blockTypeLabelKey(block.type), { defaultValue: block.type });
  };
};
