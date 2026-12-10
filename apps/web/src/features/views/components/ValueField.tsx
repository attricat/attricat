import { Box, Stack, Typography } from '@mui/material';
import { createElement, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { defaultContextCode } from '../../contexts/constants';
import { IconLabel } from '../../../components/IconLabel';
import { FieldNotesRow } from '../../extensions/fieldNotes';
import { RelationshipIcon } from '../../../components/systemIcons';
import { fileAttributeIcon } from '../../files/fileAttributeIcon';
import type {
  Attribute,
  ComponentReference,
  EditorReference,
} from '../../records/api';
import { FieldDiagnosticsButton } from '../../records/components/FieldDiagnosticsButton';
import { FieldLockIndicator } from '../../records/components/FieldLockIndicator';
import { RecordFieldRow } from '../../records/components/RecordFieldRow';
import { fieldLabelAttribute } from '../../records/components/recordFieldRowLayout';
import { useFieldLock } from '../../records/fieldLocks';
import {
  useFieldFindings,
  worstSeverity,
} from '../../records/fieldDiagnostics';
import { findingSeverityColor } from '../../rules/findingSeverity';
import { attributeLabel } from '../../records/recordDisplay';
import { attributeValueTypes } from '../../records/valueTypes';
import { FieldErrorBoundary } from './boundaries/FieldErrorBoundary';
import { resolveValueRenderer } from './registry';
import { AttributeValue } from './values/AttributeValue';
import { ValueWithSuffix } from './values/ValueWithSuffix';
import { isShown, ValueSuffixContext } from '../suffixes';
import {
  SIDE_LABEL_COLUMN,
  SIDE_LABEL_GAP,
  SIDE_LABEL_MIN_FIELD_WIDTH,
} from '../constants';

/** Room between a field and the edge of the tint that marks its findings. */
const fieldFindingTintInset = 1.5;

/** How far the icons beside a read-only label rise from its centre line. */
const labelIconLift = '-2px';

export type ResolvedValue = {
  value: unknown;
  source_context?: { id: string; code: string };
};

export const ValueField = ({
  attribute,
  resolved,
  renderEditor,
  component,
  editor: editorReference,
  contextId,
  recordId,
  suffix,
}: {
  attribute: Attribute;
  resolved?: ResolvedValue;
  /**
   * Edits the field, in a layout where every field is a row labelled beside
   * its value; it returns nothing for a value the user may not edit.
   */
  renderEditor?: (
    attribute: Attribute,
    component?: ComponentReference | null,
    editor?: EditorReference | null,
  ) => ReactNode;
  component?: ComponentReference | null;
  /** An extension's attribute editor the view names for this field. */
  editor?: EditorReference | null;
  contextId?: string;
  recordId?: string;
  /** The unit shown after a number value, such as `kg`. */
  suffix?: string;
}) => {
  const { t } = useTranslation();
  const label = attributeLabel(attribute);
  const rendered =
    renderEditor?.(attribute, component, editorReference) ?? null;
  // A number input shows the unit at its end.
  const editor =
    rendered !== null && suffix !== undefined ? (
      <ValueSuffixContext value={suffix}>{rendered}</ValueSuffixContext>
    ) : (
      rendered
    );
  const findings = useFieldFindings(attribute.code);
  const lock = useFieldLock(attribute.code);
  const severity = findings && worstSeverity(findings);
  // The view's renderer for the value, or the plain one; a registered
  // component, not one made while rendering.
  const shownValue = createElement(
    resolveValueRenderer(component) ?? AttributeValue,
    { attribute, component, contextId, recordId, value: resolved?.value },
  );
  const value = (
    <Stack spacing={0.5} sx={{ minWidth: 0 }}>
      {suffix !== undefined && isShown(resolved?.value) ? (
        <ValueWithSuffix suffix={suffix}>{shownValue}</ValueWithSuffix>
      ) : (
        shownValue
      )}
      {resolved?.source_context &&
        contextId &&
        resolved.source_context.id !== contextId && (
          <Typography color="textSecondary" variant="caption">
            {resolved.source_context.code === defaultContextCode
              ? t('views.inheritedFromDefaultContext')
              : t('views.inheritedFromContext', {
                  context: resolved.source_context.code,
                })}
          </Typography>
        )}
    </Stack>
  );
  const lockIndicator = lock && <FieldLockIndicator reason={lock} />;
  // An editor lays out its own row; a field it leaves read-only is a row too,
  // so the layout reads alike throughout.
  const field =
    editor ??
    (renderEditor ? (
      <RecordFieldRow
        attribute={attribute}
        editor={editorReference}
        readOnly
        recordId={recordId}
        resolved={resolved}
        trailing={lockIndicator}
      >
        {value}
      </RecordFieldRow>
    ) : (
      <ReadOnlyField
        attribute={attribute}
        editor={editorReference}
        lockIndicator={lockIndicator}
        recordId={recordId}
        resolved={resolved}
      >
        {value}
      </ReadOnlyField>
    ));
  return (
    <FieldErrorBoundary
      fallbackMessage={t('views.unableToRenderAttribute', { attribute: label })}
      logLabel={label}
    >
      <Stack
        // An editor marks its own field.
        data-field-code={editor === null ? attribute.code : undefined}
        spacing={0.5}
        sx={{
          // The tint reaches past the field by as much as it pads it, so
          // marking a field with data quality findings does not move the
          // layout.
          ...(severity && {
            bgcolor: `${findingSeverityColor(severity)}.tint`,
            borderRadius: 1,
            m: -fieldFindingTintInset,
            p: fieldFindingTintInset,
          }),
        }}
      >
        {field}
        <FieldNotesRow attributeCode={attribute.code} />
      </Stack>
    </FieldErrorBoundary>
  );
};

/**
 * A field of a read-only view: its label beside its value when there is
 * room, so values line up in one column to read down, with the field's lock
 * and details after the label.
 */
const ReadOnlyField = ({
  attribute,
  children,
  editor,
  lockIndicator,
  recordId,
  resolved,
}: {
  attribute: Attribute;
  children: ReactNode;
  editor?: EditorReference | null;
  lockIndicator: ReactNode;
  recordId?: string;
  resolved?: ResolvedValue;
}) => {
  // File and relationship labels lead with what the field holds.
  const labelIcon =
    attribute.value_type === attributeValueTypes.file
      ? fileAttributeIcon(attribute)
      : attribute.value_type === attributeValueTypes.relationship
        ? RelationshipIcon
        : undefined;
  const label = attributeLabel(attribute);
  return (
    <Box sx={{ containerType: 'inline-size' }}>
      <Box
        sx={{
          display: 'grid',
          rowGap: 0.5,
          [`@container (min-width: ${SIDE_LABEL_MIN_FIELD_WIDTH}px)`]: {
            alignItems: 'baseline',
            columnGap: SIDE_LABEL_GAP,
            gridTemplateColumns: `${SIDE_LABEL_COLUMN} minmax(0, 1fr)`,
          },
        }}
      >
        <Box
          {...{ [fieldLabelAttribute]: attribute.code }}
          sx={{
            alignItems: 'center',
            display: 'flex',
            gap: 0.5,
            minWidth: 0,
          }}
        >
          <Typography
            sx={{ color: 'text.secondary', fontWeight: 'fontWeightBold' }}
            variant="body2"
          >
            {labelIcon ? (
              <IconLabel icon={labelIcon}>{label}</IconLabel>
            ) : (
              label
            )}
          </Typography>
          {/* Centred on the line box, the icons sit low against the
              label's letters; lifted, they end near its baseline. */}
          <Box
            sx={{
              alignItems: 'center',
              display: 'flex',
              gap: 0.5,
              transform: `translateY(${labelIconLift})`,
            }}
          >
            {lockIndicator}
            <FieldDiagnosticsButton
              attribute={attribute}
              editor={editor}
              recordId={recordId}
              resolved={resolved}
            />
          </Box>
        </Box>
        {children}
      </Box>
    </Box>
  );
};
