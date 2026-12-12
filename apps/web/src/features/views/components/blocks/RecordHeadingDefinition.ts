import {
  viewBlockTypes,
  type ViewDefinition,
  type ViewNode,
} from '../../../records/api';
import { isLayoutView, viewNodes } from '../../layoutView';

export const recordHeadingComponentId = 'attricat.record_heading';

type StackNode = Extract<
  ViewNode,
  { type: typeof viewBlockTypes.stack | typeof viewBlockTypes.section }
>;

/** The first stack of a layout that the record heading component renders. */
export const findRecordHeading = (
  view: ViewDefinition | undefined,
): StackNode | undefined =>
  isLayoutView(view)
    ? viewNodes(view).find(
        (node): node is StackNode =>
          node.type === viewBlockTypes.stack &&
          node.component?.id === recordHeadingComponentId,
      )
    : undefined;
