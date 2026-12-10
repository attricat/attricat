import { Box, Stack, Typography } from '@mui/material';
import type { ReactNode } from 'react';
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
import { useFieldLock } from '../../records/fieldLocks';
import {
  useFieldDiagnostics,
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
import { attributeKindIcon } from '../../visual-editor/fieldKindIcons';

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
  fieldRows = false,
}: {
  attribute: Attribute;
  resolved?: ResolvedValue;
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
  /**
   * The field is a row whose type icon opens its details, as on the record
   * page; an editor then labels its own row.
   */
  fieldRows?: boolean;
}) => {
  const { t } = useTranslation();
  const label = attributeLabel(attribute);
  // File and relationship labels lead with what the field holds.
  const labelIcon =
    attribute.value_type === attributeValueTypes.file
      ? fileAttributeIcon(attribute)
      : attribute.value_type === attributeValueTypes.relationship
        ? RelationshipIcon
        : undefined;
  // An editor host returns nothing for a value it does not let the user edit.
  const rendered =
    renderEditor?.(attribute, component, editorReference) ?? null;
  // A number input shows the unit at its end.
  const editor =
    rendered !== null && suffix !== undefined ? (
      <ValueSuffixContext value={suffix}>{rendered}</ValueSuffixContext>
    ) : (
      rendered
    );
  const showsSuffix = suffix !== undefined && isShown(resolved?.value);
  // Beside editors a read-only field keeps its label above, as they do.
  const sideLabels = renderEditor === undefined;
  const diagnostics = useFieldDiagnostics();
  const findings = useFieldFindings(attribute.code);
  const lock = useFieldLock(attribute.code);
  const severity = findings && worstSeverity(findings);
  const diagnosticsButton = (
    <FieldDiagnosticsButton
      attribute={attribute}
      editor={editorReference}
      icon={fieldRows ? attributeKindIcon(attribute) : undefined}
      recordId={recordId}
      resolved={resolved}
    />
  );
  // The diagnostics button keeps beside an editor, clear of its outline,
  // label and save status.
  const editorField =
    editor !== null && diagnostics && !fieldRows ? (
      <Box sx={{ alignItems: 'flex-start', display: 'flex', gap: 0.5 }}>
        <Box sx={{ flex: 1, minWidth: 0 }}>{editor}</Box>
        <Box sx={{ flexShrink: 0, pt: 0.25 }}>
          <FieldDiagnosticsButton
            attribute={attribute}
            editor={editorReference}
            recordId={recordId}
            resolved={resolved}
          />
        </Box>
      </Box>
    ) : (
      editor
    );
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
          // A read-only view lays each label beside its value when there is
          // room, so values line up in one column to read down.
          ...(sideLabels && { containerType: 'inline-size' }),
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
        {editorField !== null ? (
          editorField
        ) : (
          <Box
            sx={{
              display: 'grid',
              rowGap: 0.5,
              ...(sideLabels && {
                [`@container (min-width: ${SIDE_LABEL_MIN_FIELD_WIDTH}px)`]: {
                  alignItems: 'baseline',
                  columnGap: SIDE_LABEL_GAP,
                  gridTemplateColumns: `${SIDE_LABEL_COLUMN} minmax(0, 1fr)`,
                },
              }),
            }}
          >
            <Box
              sx={{
                alignItems: 'center',
                display: 'flex',
                gap: 0.5,
                minWidth: 0,
              }}
            >
              {fieldRows && diagnosticsButton}
              <Typography
                sx={{ color: 'text.secondary', fontWeight: 'fontWeightBold' }}
                variant="body2"
              >
                {labelIcon && !fieldRows ? (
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
                {lock && <FieldLockIndicator reason={lock} />}
                {!fieldRows && diagnosticsButton}
              </Box>
            </Box>
            <Stack spacing={0.5} sx={{ minWidth: 0 }}>
              {(() => {
                const ValueRenderer =
                  resolveValueRenderer(component) ?? AttributeValue;
                const value = (
                  <ValueRenderer
                    attribute={attribute}
                    component={component}
                    contextId={contextId}
                    recordId={recordId}
                    value={resolved?.value}
                  />
                );
                return showsSuffix ? (
                  <ValueWithSuffix suffix={suffix}>{value}</ValueWithSuffix>
                ) : (
                  value
                );
              })()}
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
          </Box>
        )}
        <FieldNotesRow attributeCode={attribute.code} />
      </Stack>
    </FieldErrorBoundary>
  );
};
