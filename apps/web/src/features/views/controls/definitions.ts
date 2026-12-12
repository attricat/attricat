import type { ComponentType } from 'react';
import { attributeValueTypes } from '../../records/valueTypes';
import { VIEW_COMPONENT_IDS, VIEW_COMPONENT_VERSION } from '../constants';
import type {
  ValueEditorProps,
  ValueRenderer,
  ViewComponentDefinition,
} from '../components/componentTypes';
import { validateColor } from './color';
import { ColorEditor, ColorValue } from './colorControl';
import { validateEmail } from './email';
import {
  EmailEditor,
  EmailValue,
  PhoneEditor,
  PhoneValue,
  UrlEditor,
  UrlValue,
} from './linkControls';
import { MarkdownFieldEditor, MarkdownValue } from './markdownControl';
import { validateStarRating } from './starRating';
import { StarRatingEditor, StarRatingValue } from './starRatingControl';
import { validateUrl } from './url';

/*
 * Opt-in controls for a field of one value type: a display component and the
 * edit component it is paired with. They change presentation and web-form
 * validation only; persisted constraints belong in JSON Schema.
 */

type ValueType = ViewComponentDefinition['value_types'][number];
type Placements = ViewComponentDefinition['placements'];

const detailAndTable: Placements = ['field', 'table'];
const detailOnly: Placements = ['field'];

const controlDisplay = (
  valueType: ValueType,
  id: string,
  editComponentId: string,
  valueRenderer: ValueRenderer,
  placements: Placements = detailAndTable,
): ViewComponentDefinition => ({
  id,
  editComponentId,
  version: VIEW_COMPONENT_VERSION,
  capabilities: ['display'],
  placements,
  value_types: [valueType],
  allowed_props: [],
  valueRenderer,
});

const controlEdit = (
  valueType: ValueType,
  id: string,
  valueEditor: ComponentType<ValueEditorProps>,
  behavior: Pick<
    ViewComponentDefinition,
    'validateValue' | 'preservesWhitespace' | 'editsOnRequest'
  > = {},
): ViewComponentDefinition => ({
  id,
  version: VIEW_COMPONENT_VERSION,
  capabilities: ['edit'],
  placements: detailOnly,
  value_types: [valueType],
  allowed_props: [],
  valueEditor,
  ...behavior,
});

const stringDisplay = controlDisplay.bind(null, attributeValueTypes.string);
const stringEdit = controlEdit.bind(null, attributeValueTypes.string);

const colorDisplayComponent = stringDisplay(
  VIEW_COMPONENT_IDS.colorDisplay,
  VIEW_COMPONENT_IDS.colorEdit,
  ColorValue,
);
const colorEditComponent = stringEdit(
  VIEW_COMPONENT_IDS.colorEdit,
  ColorEditor,
  { validateValue: validateColor },
);

const emailDisplayComponent = stringDisplay(
  VIEW_COMPONENT_IDS.emailDisplay,
  VIEW_COMPONENT_IDS.emailEdit,
  EmailValue,
);
const emailEditComponent = stringEdit(
  VIEW_COMPONENT_IDS.emailEdit,
  EmailEditor,
  { validateValue: validateEmail, editsOnRequest: true },
);

const urlDisplayComponent = stringDisplay(
  VIEW_COMPONENT_IDS.urlDisplay,
  VIEW_COMPONENT_IDS.urlEdit,
  UrlValue,
);
export const urlEditComponent = stringEdit(
  VIEW_COMPONENT_IDS.urlEdit,
  UrlEditor,
  { validateValue: validateUrl, editsOnRequest: true },
);

const phoneDisplayComponent = stringDisplay(
  VIEW_COMPONENT_IDS.phoneDisplay,
  VIEW_COMPONENT_IDS.phoneEdit,
  PhoneValue,
);
const phoneEditComponent = stringEdit(
  VIEW_COMPONENT_IDS.phoneEdit,
  PhoneEditor,
  { editsOnRequest: true },
);

const markdownDisplayComponent = stringDisplay(
  VIEW_COMPONENT_IDS.markdownDisplay,
  VIEW_COMPONENT_IDS.markdownEdit,
  MarkdownValue,
  detailOnly,
);
const markdownEditComponent = stringEdit(
  VIEW_COMPONENT_IDS.markdownEdit,
  MarkdownFieldEditor,
  { preservesWhitespace: true, editsOnRequest: true },
);

const starRatingDisplayComponent = controlDisplay(
  attributeValueTypes.integer,
  VIEW_COMPONENT_IDS.starRatingDisplay,
  VIEW_COMPONENT_IDS.starRatingEdit,
  StarRatingValue,
);
const starRatingEditComponent = controlEdit(
  attributeValueTypes.integer,
  VIEW_COMPONENT_IDS.starRatingEdit,
  StarRatingEditor,
  { validateValue: validateStarRating },
);

/** Registered in this order; `contracts/view-components.json` must match. */
export const fieldControlComponents = [
  colorDisplayComponent,
  colorEditComponent,
  emailDisplayComponent,
  emailEditComponent,
  urlDisplayComponent,
  urlEditComponent,
  phoneDisplayComponent,
  phoneEditComponent,
  markdownDisplayComponent,
  markdownEditComponent,
  starRatingDisplayComponent,
  starRatingEditComponent,
];
