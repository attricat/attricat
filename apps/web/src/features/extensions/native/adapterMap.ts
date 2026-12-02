import type { ComponentType } from 'react';
import { type AdapterProps } from './adapterSupport';
import {
  ButtonAdapter,
  CheckboxAdapter,
  IconButtonAdapter,
  NumberFieldAdapter,
  SelectAdapter,
  SwitchAdapter,
  TextFieldAdapter,
} from './inputAdapters';
import {
  BadgeAdapter,
  DividerAdapter,
  EmptyStateAdapter,
  GridAdapter,
  HeadingAdapter,
  LinkAdapter,
  StackAdapter,
  TextAdapter,
} from './layoutAdapters';
import { TableAdapter } from './tableAdapter';
import type { UiKitElementName } from './generated/uiKit';

/** The host's drawing of every UI kit element. */
export const nativeAdapters: Record<
  UiKitElementName,
  ComponentType<AdapterProps>
> = {
  Stack: StackAdapter,
  Grid: GridAdapter,
  Divider: DividerAdapter,
  Text: TextAdapter,
  Heading: HeadingAdapter,
  Button: ButtonAdapter,
  IconButton: IconButtonAdapter,
  TextField: TextFieldAdapter,
  NumberField: NumberFieldAdapter,
  Select: SelectAdapter,
  Checkbox: CheckboxAdapter,
  Switch: SwitchAdapter,
  Badge: BadgeAdapter,
  Link: LinkAdapter,
  Table: TableAdapter,
  EmptyState: EmptyStateAdapter,
};
