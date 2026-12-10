import {
  Box,
  IconButton,
  Popover,
  Stack,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  CircleAlertIcon,
  CodeXmlIcon,
  InfoIcon,
  type LucideIcon,
} from 'lucide-react';
import { useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { monoFontFamily } from '../../../app/theme';
import { compactIconSize, smallIconSize } from '../../../components/iconSizes';
import { findingSeverityColor } from '../../rules/findingSeverity';
import type { Attribute } from '../api';
import { attributeCardinalities } from '../constants';
import {
  useFieldDiagnostics,
  useFieldFindings,
  worstSeverity,
} from '../fieldDiagnostics';
import { fileAttributeHint } from '../attributeHints';
import { attributeLabel } from '../recordDisplay';
import { attributeValueTypes } from '../valueTypes';
import { useRevealField } from '../../views/fieldReveal';
import { FieldConnectionList } from './FieldConnectionList';
import { FieldDiagnosticSection } from './FieldDiagnosticSection';
import { FieldEditorDiagnosis } from './FieldEditorDiagnosis';
import { FieldFindingsDetails } from './FieldFindingsDetails';
import { FieldValueSource } from './FieldValueSource';
import { ValueTypeLabel } from './ValueTypeLabel';
import type { ResolvedValue } from '../../views/components/ValueField';
import type { EditorReference } from '../../views/schemas';
import {
  fallbackEditorStates,
  useAttributeEditorDiagnosis,
  type AttributeEditorDiagnosis,
} from '../../extensions/native/attributeEditorStatus';
import { CopyIconButton } from '../../../components/CopyIconButton';
import { fieldTypeIconPadding } from './recordFieldRowLayout';
import { RouterLink } from '../../../components/RouterLink';

const diagnosticsPopoverMaxWidth = 360;
/** Keeps a type icon button about as tall as a line of its label. */
const typeIconPadding = `${fieldTypeIconPadding}px`;

type FieldDiagnosticsProps = {
  attribute: Attribute;
  resolved?: ResolvedValue;
  /** An extension's attribute editor the view names for this field. */
  editor?: EditorReference | null;
  recordId?: string;
  /**
   * The field's type icon, shown in place of the info icon. Where there are
   * no details to open, it stays as a plain icon.
   */
  icon?: LucideIcon;
};

/** Reads the extension runtime only for a field that names an editor. */
const FieldWithEditorDiagnostics = (
  props: FieldDiagnosticsProps & { editor: EditorReference },
) => (
  <FieldDiagnostics
    {...props}
    editorDiagnosis={useAttributeEditorDiagnosis(
      props.attribute,
      props.editor,
      props.recordId,
    )}
  />
);

/**
 * A field's code, value type, value source and data quality findings, from
 * a small button beside the field. Renders nothing outside the record page.
 */
export const FieldDiagnosticsButton = (props: FieldDiagnosticsProps) =>
  props.editor ? (
    <FieldWithEditorDiagnostics {...props} editor={props.editor} />
  ) : (
    <FieldDiagnostics {...props} />
  );

/** A type icon that opens nothing, sized like the button it stands for. */
const PlainTypeIcon = ({ icon: Icon }: { icon: LucideIcon }) => (
  <Box
    aria-hidden
    component="span"
    sx={{ color: 'text.secondary', display: 'flex', p: typeIconPadding }}
  >
    <Icon size={compactIconSize} />
  </Box>
);

/** A field's code, in the monospace face, wrapping anywhere if long. */
const codeSx = { fontFamily: monoFontFamily, overflowWrap: 'anywhere' };

const FieldDiagnostics = ({
  attribute,
  recordId,
  resolved,
  editorDiagnosis,
  icon: typeIcon,
}: FieldDiagnosticsProps & {
  editorDiagnosis?: AttributeEditorDiagnosis;
}) => {
  const { t } = useTranslation();
  const diagnostics = useFieldDiagnostics();
  const findings = useFieldFindings(attribute.code);
  // A field that fell back from its extension editor reads as a warning, so
  // the problem shows without opening the details.
  const editorProblem =
    editorDiagnosis !== undefined &&
    fallbackEditorStates.has(editorDiagnosis.state);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  // Set when the popover closes to lead to another field, which keeps focus.
  const [revealing, setRevealing] = useState(false);
  // Runs once the popover has closed, whose focus trap would take focus back.
  const afterClose = useRef<() => void>(undefined);
  const revealField = useRevealField();
  const plain = typeIcon ? <PlainTypeIcon icon={typeIcon} /> : null;
  if (!diagnostics) return plain;
  const showInDefinition = diagnostics.showInDefinition?.(attribute.code);
  const label = attributeLabel(attribute);
  const connections =
    diagnostics.connections?.filter((connection) =>
      connection.attributeCodes.includes(attribute.code),
    ) ?? [];
  const severity = findings && worstSeverity(findings);
  const problem = Boolean(severity) || editorProblem;
  // A blueprint preview can hide details; a field with something wrong
  // keeps its button there, since nowhere else on the field does that show.
  const hidden = diagnostics.detailsHidden;
  if (hidden && !problem) return plain;
  const Icon = problem ? CircleAlertIcon : (typeIcon ?? InfoIcon);
  return (
    <>
      <Tooltip title={t('records.fieldDiagnostics.tooltip')}>
        <IconButton
          aria-label={
            findings?.length
              ? t('records.fieldDiagnostics.openWithFindings', {
                  count: findings.length,
                  field: label,
                })
              : t('records.fieldDiagnostics.open', { field: label })
          }
          onClick={(event) => {
            setRevealing(false);
            setAnchor(event.currentTarget);
          }}
          size="small"
          sx={{
            ...(typeIcon && { p: typeIconPadding }),
            color: severity
              ? `${findingSeverityColor(severity)}.main`
              : editorProblem
                ? 'warning.main'
                : 'text.secondary',
          }}
        >
          <Icon size={compactIconSize} />
        </IconButton>
      </Tooltip>
      <Popover
        anchorEl={anchor}
        anchorOrigin={{ horizontal: 'left', vertical: 'bottom' }}
        disableRestoreFocus={revealing}
        onClose={() => setAnchor(null)}
        open={Boolean(anchor)}
        slotProps={{
          paper: { sx: { maxWidth: diagnosticsPopoverMaxWidth, p: 2 } },
          transition: {
            onExited: () => {
              afterClose.current?.();
              afterClose.current = undefined;
            },
          },
        }}
      >
        <Stack spacing={2}>
          <Typography
            component="h2"
            sx={{ fontWeight: 'fontWeightBold' }}
            variant="body2"
          >
            {label}
          </Typography>
          <FieldDiagnosticSection title={t('records.fieldDiagnostics.code')}>
            <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
              {diagnostics.blueprint ? (
                // The code leads to its blueprint, which points it out.
                <Tooltip title={t('records.fieldDiagnostics.showInBlueprint')}>
                  <RouterLink
                    params={{ blueprintId: diagnostics.blueprint.id }}
                    search={{
                      attribute: attribute.code,
                      version: diagnostics.blueprint.version,
                    }}
                    sx={codeSx}
                    to="/manage/blueprints/$blueprintId"
                    underline="hover"
                    variant="body2"
                  >
                    <code>{attribute.code}</code>
                  </RouterLink>
                </Tooltip>
              ) : (
                <Typography component="code" sx={codeSx} variant="body2">
                  {attribute.code}
                </Typography>
              )}
              <CopyIconButton
                label={t('records.fieldDiagnostics.copyCode')}
                value={attribute.code}
              />
              {diagnostics.showInDefinition && (
                <Tooltip
                  title={
                    showInDefinition
                      ? t('records.fieldDiagnostics.showInDefinition')
                      : t('records.fieldDiagnostics.notInDefinition')
                  }
                >
                  <span>
                    <IconButton
                      aria-label={t(
                        'records.fieldDiagnostics.showInDefinition',
                      )}
                      disabled={!showInDefinition}
                      onClick={() => {
                        afterClose.current = showInDefinition;
                        setRevealing(true);
                        setAnchor(null);
                      }}
                      size="small"
                    >
                      <CodeXmlIcon size={smallIconSize} />
                    </IconButton>
                  </span>
                </Tooltip>
              )}
            </Stack>
          </FieldDiagnosticSection>
          <FieldDiagnosticSection
            title={t('records.fieldDiagnostics.valueType')}
          >
            <Typography component="div" variant="body2">
              <ValueTypeLabel valueType={attribute.value_type} />
            </Typography>
            {attribute.value_type === attributeValueTypes.relationship &&
              attribute.cardinality && (
                <Typography color="textSecondary" variant="body2">
                  {attribute.cardinality === attributeCardinalities.many
                    ? t('records.fieldDiagnostics.linksToMany')
                    : t('records.fieldDiagnostics.linksToOne')}
                </Typography>
              )}
          </FieldDiagnosticSection>
          {attribute.file_policy && (
            <FieldDiagnosticSection title={t('records.fieldDiagnostics.files')}>
              <Typography variant="body2">
                {fileAttributeHint(attribute, t)}
              </Typography>
              {/* A new record's files wait for it; the editor says so. */}
              {recordId && !attribute.readonly && (
                <Typography color="textSecondary" variant="body2">
                  {t('files.savedImmediately')}
                </Typography>
              )}
            </FieldDiagnosticSection>
          )}
          <FieldValueSource attribute={attribute} resolved={resolved} />
          {connections.length > 0 && (
            <FieldDiagnosticSection
              title={t('records.fieldDiagnostics.connections')}
            >
              <FieldConnectionList
                attributeCode={attribute.code}
                attributes={diagnostics.attributes ?? []}
                connections={connections}
                onReveal={
                  revealField
                    ? (code) => {
                        setRevealing(true);
                        setAnchor(null);
                        revealField(code);
                      }
                    : undefined
                }
              />
            </FieldDiagnosticSection>
          )}
          {editorDiagnosis && (
            <FieldDiagnosticSection title={t('records.fieldDiagnostics.input')}>
              <FieldEditorDiagnosis diagnosis={editorDiagnosis} />
            </FieldDiagnosticSection>
          )}
          <FieldFindingsDetails attribute={attribute} />
        </Stack>
      </Popover>
    </>
  );
};
