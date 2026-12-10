import { ImageIcon, ImagesIcon, ListIcon, type LucideIcon } from 'lucide-react';
import {
  AssignedUserIcon,
  RecordControlIcon,
  ReusableAttributeIcon,
} from '../../components/systemIcons';
import { valueTypeIcons } from '../records/valueTypeIcons';
import { attributeValueTypes } from '../records/valueTypes';
import { fieldKinds, type FieldKind } from './constants';
import { recordAttributeKind } from './visualModel';

/** Each field kind's icon, matching its value type's where it has one. */
export const fieldKindIcons = {
  [fieldKinds.text]: valueTypeIcons[attributeValueTypes.string],
  [fieldKinds.choice]: ListIcon,
  [fieldKinds.number]: valueTypeIcons[attributeValueTypes.number],
  [fieldKinds.integer]: valueTypeIcons[attributeValueTypes.integer],
  [fieldKinds.boolean]: valueTypeIcons[attributeValueTypes.boolean],
  [fieldKinds.date]: valueTypeIcons[attributeValueTypes.date],
  [fieldKinds.datetime]: valueTypeIcons[attributeValueTypes.datetime],
  [fieldKinds.time]: valueTypeIcons[attributeValueTypes.time],
  [fieldKinds.link]: valueTypeIcons[attributeValueTypes.relationship],
  [fieldKinds.file]: valueTypeIcons[attributeValueTypes.file],
  [fieldKinds.photo]: ImageIcon,
  [fieldKinds.gallery]: ImagesIcon,
  [fieldKinds.person]: AssignedUserIcon,
  [fieldKinds.status]: RecordControlIcon,
  [fieldKinds.ownedRecords]: valueTypeIcons[attributeValueTypes.ownedRecords],
  [fieldKinds.included]: ReusableAttributeIcon,
  [fieldKinds.other]: valueTypeIcons[attributeValueTypes.json],
} as const satisfies Record<FieldKind, LucideIcon>;

export const fieldKindLabelKey = (kind: FieldKind) =>
  `blueprintVisual.kinds.${kind}` as const;

/** The icon of a record attribute's field kind, as the visual editor shows it. */
export const attributeKindIcon = (
  attribute: Parameters<typeof recordAttributeKind>[0],
): LucideIcon => fieldKindIcons[recordAttributeKind(attribute)];
