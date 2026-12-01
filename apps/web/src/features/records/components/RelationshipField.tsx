import {
  forwardRef,
  useContext,
  useId,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import { useTranslation } from 'react-i18next';
import { useQuery } from '@tanstack/react-query';
import {
  Box,
  Button,
  IconButton,
  InputAdornment,
  Stack,
  TextField,
  Tooltip,
  type InputBaseComponentProps,
  type SxProps,
  type Theme,
} from '@mui/material';
import { quietOutlinedActionButtonSx } from '../../../components/CompactOutlinedActionButton';
import {
  RelationshipIcon,
  RelationshipPickerIcon,
} from '../../../components/systemIcons';
import type { Attribute } from '../api';
import { attributeCardinalities, RELATIONSHIP_ID_JOINER } from '../constants';
import { recordBlueprintsOptions } from '../queryOptions';
import {
  allowedTargetBlueprints,
  relationshipIdsForField,
} from '../recordForm';
import { useRelatedRecordPreview } from '../linkedRecord';
import { attributeLabel } from '../recordDisplay';
import {
  RelatedRecordPreviewDetails,
  RelatedRecordPreviewToggle,
} from './RelatedRecordPreview';
import { RelationshipPickerDialog } from './RelationshipPickerDialog';
import { CompactFieldsContext } from './compactFields';
import {
  relationshipPickerFilters,
  RelationshipScopeContext,
  relationshipScopeFilters,
} from './relationshipScope';
import {
  useRecentlyPreviewedRecords,
  type RelationshipPickerSelectMany,
} from './useRecentlyPreviewedRecords';
import { RelationshipSelectionPills } from './RelationshipSelectionPills';
import { RelationshipAutocomplete } from './RelationshipAutocomplete';
import {
  QuickCreateRecordDrawer,
  type QuickCreateRequest,
} from './QuickCreateRecordDrawer';
import { useCanQuickCreate } from './quickCreateContext';
import { useRelationshipSelectionLabels } from './useRelationshipSelectionLabels';
import { smallIconSize } from '../../../components/iconSizes';
import { FieldHint } from '../../../components/FieldHint';

const relationshipAdornment = (
  <InputAdornment position="start">
    <RelationshipIcon size={smallIconSize} />
  </InputAdornment>
);

/** Height of a pill and of the selector button beside the pills. */
const pillRowHeight = '24px';
/**
 * Padding that keeps one row of pills as tall as a text field's input
 * (MUI gives it 16.5px padding around a 1.4375em line).
 */
const pillRowPadding = `calc(16.5px - (${pillRowHeight} - 1.4375em) / 2)`;

/**
 * One row of pills as tall as a table cell's text input, which has 6px
 * padding around its line.
 */
const compactRelationshipInputSx = {
  '& .MuiInputBase-input': {
    height: 'auto',
    py: `calc(6px - (${pillRowHeight} - 1.4375em) / 2)`,
  },
} satisfies SxProps<Theme>;

/** Lets the pills grow the outlined field over several rows. */
const relationshipInputSx = {
  alignItems: 'flex-start',
  '& .MuiInputAdornment-root': {
    alignSelf: 'flex-start',
    height: pillRowHeight,
    maxHeight: 'none',
    mt: pillRowPadding,
  },
  '& .MuiInputBase-input': { height: 'auto', py: pillRowPadding },
} satisfies SxProps<Theme>;

/**
 * Stands in for the input of an outlined text field so the selected pills get
 * its label, border, and focus, error, and disabled states. Focus moving
 * between the pills and the selector button reads as focus on the field.
 */
const RelationshipFieldInput = forwardRef<
  HTMLDivElement,
  InputBaseComponentProps
>(
  (
    {
      'aria-describedby': describedBy,
      'aria-labelledby': labelledBy,
      children,
      className,
      onBlur,
      onFocus,
    },
    ref,
  ) => (
    <Box
      aria-describedby={describedBy}
      aria-labelledby={labelledBy}
      className={className}
      onBlur={onBlur}
      onFocus={onFocus}
      ref={ref}
      role="group"
    >
      {children as ReactNode}
    </Box>
  ),
);

export const RelationshipField = ({
  attribute,
  disabled = false,
  error,
  helperText,
  linkToRecords = false,
  onChange,
  required,
  value,
}: {
  attribute: Attribute;
  disabled?: boolean;
  required?: boolean;
  error?: string;
  helperText?: string;
  /** Lets each selected record be opened from its pill. */
  linkToRecords?: boolean;
  onChange: (value: string) => void;
  value: string;
}) => {
  const { t } = useTranslation();
  const fieldId = useId();
  const [open, setOpen] = useState(false);
  // Each opening mounts a fresh picker, starting from the field's value.
  const [openings, setOpenings] = useState(0);
  // Kept across openings, so a preview tab opened earlier can still select.
  const previewSelectRef = useRef<((id: string) => void) | null>(null);
  const previewSelectManyRef = useRef<RelationshipPickerSelectMany | null>(
    null,
  );
  const recentPreviews = useRecentlyPreviewedRecords(
    (id) => previewSelectRef.current?.(id),
    (ids, labels) => previewSelectManyRef.current?.(ids, labels),
  );
  const restrictedTargets = allowedTargetBlueprints(attribute);
  // A relationship that names no target blueprint may link to any of them.
  const anyBlueprint = restrictedTargets.length === 0;
  const recordBlueprints = useQuery({
    ...recordBlueprintsOptions(),
    enabled: anyBlueprint,
  });
  const allowedTargets = anyBlueprint
    ? (recordBlueprints.data ?? []).map((blueprint) => blueprint.code)
    : restrictedTargets;
  const selectedIds = relationshipIdsForField(value);
  const targetFilters = relationshipScopeFilters(
    attribute,
    useContext(RelationshipScopeContext),
  );
  const isSingle = attribute.cardinality === attributeCardinalities.one;
  const selectorDisabled = disabled || allowedTargets.length === 0;
  const selectorOpen = open && !selectorDisabled;
  const selectionLabels = useRelationshipSelectionLabels(selectedIds);
  const compact = useContext(CompactFieldsContext);
  const preview = useRelatedRecordPreview(
    attribute,
    selectedIds.length === 1 && !compact ? selectedIds[0] : undefined,
  );

  const previewLabel = preview
    ? (selectionLabels.get(preview.recordId) ?? preview.recordId)
    : '';
  const selectorLabel = t('records.openRelationshipSelectorFor', {
    field: attributeLabel(attribute),
  });
  const openSelector = () => {
    setOpenings((count) => count + 1);
    setOpen(true);
  };
  const targetValueFilters = relationshipPickerFilters(attribute);
  // Creating a target in place, from the picker or the autocomplete.
  const canQuickCreate = useCanQuickCreate() && !disabled;
  const [createRequest, setCreateRequest] = useState<QuickCreateRequest | null>(
    null,
  );
  const requestCreate = (blueprint: string, query: string) =>
    setCreateRequest({ blueprint, query, targetFilters, targetValueFilters });
  const quickCreateDrawer = canQuickCreate && (
    <QuickCreateRecordDrawer
      onClose={() => setCreateRequest(null)}
      onCreated={(id) => {
        setCreateRequest(null);
        if (isSingle) {
          onChange(id);
          setOpen(false);
        } else if (selectorOpen) {
          // The picker keeps its other choices and adds the new record.
          previewSelectRef.current?.(id);
        } else onChange([...selectedIds, id].join(RELATIONSHIP_ID_JOINER));
      }}
      request={createRequest}
    />
  );
  const pickerDialog = (
    <RelationshipPickerDialog
      allowedTargets={allowedTargets}
      anyBlueprint={anyBlueprint}
      initialIds={selectedIds}
      isSingle={isSingle}
      key={openings}
      onApply={(ids) => {
        if (!disabled) onChange(ids.join(RELATIONSHIP_ID_JOINER));
        setOpen(false);
      }}
      onClose={() => setOpen(false)}
      onCreate={canQuickCreate ? requestCreate : undefined}
      open={selectorOpen}
      previewSelectRef={previewSelectRef}
      previewSelectManyRef={previewSelectManyRef}
      recentPreviews={recentPreviews}
      selectionLabels={selectionLabels}
      targetFilters={targetFilters}
      targetValueFilters={targetValueFilters}
    />
  );
  // One record of one blueprint is picked by typing; other relationships
  // keep the pills and the picker.
  const autocompleteTarget =
    isSingle && restrictedTargets.length === 1
      ? restrictedTargets[0]
      : undefined;
  if (autocompleteTarget)
    return (
      <>
        <RelationshipAutocomplete
          browseLabel={selectorLabel}
          compact={compact}
          disabled={disabled}
          error={error}
          helperText={helperText}
          label={attributeLabel(attribute)}
          onBrowse={openSelector}
          onChange={(id) => {
            if (!disabled) onChange(id);
          }}
          onCreate={
            canQuickCreate
              ? (query) => requestCreate(autocompleteTarget, query)
              : undefined
          }
          previewAction={
            preview && (
              <RelatedRecordPreviewToggle
                label={previewLabel}
                preview={preview}
              />
            )
          }
          previewDetails={
            preview && (
              <RelatedRecordPreviewDetails
                label={previewLabel}
                preview={preview}
              />
            )
          }
          required={required}
          selectedLabel={
            selectedIds[0] ? selectionLabels.get(selectedIds[0]) : undefined
          }
          targetBlueprint={autocompleteTarget}
          targetFilters={targetFilters}
          targetValueFilters={targetValueFilters}
          value={selectedIds[0] ?? ''}
        />
        {pickerDialog}
        {quickCreateDrawer}
      </>
    );

  return (
    <>
      <TextField
        error={Boolean(error)}
        disabled={disabled}
        fullWidth
        helperText={
          error ?? (helperText && <FieldHint>{helperText}</FieldHint>)
        }
        id={fieldId}
        label={attributeLabel(attribute)}
        required={required}
        slotProps={{
          htmlInput: {
            'aria-labelledby': `${fieldId}-label`,
            children: (
              <Stack sx={{ minWidth: 0 }}>
                <RelationshipSelectionPills
                  action={
                    <>
                      {preview && (
                        <RelatedRecordPreviewToggle
                          label={previewLabel}
                          preview={preview}
                        />
                      )}
                      {compact ? (
                        // A tooltip can't follow a disabled button, so a
                        // span holds it.
                        <Tooltip title={selectorLabel}>
                          <span>
                            <IconButton
                              aria-label={selectorLabel}
                              color="primary"
                              disabled={selectorDisabled}
                              onClick={openSelector}
                              size="small"
                              sx={{ p: 0.25 }}
                            >
                              <RelationshipPickerIcon size={smallIconSize} />
                            </IconButton>
                          </span>
                        </Tooltip>
                      ) : (
                        <Button
                          aria-label={selectorLabel}
                          color="inherit"
                          disabled={selectorDisabled}
                          onClick={openSelector}
                          size="small"
                          startIcon={
                            <RelationshipPickerIcon size={smallIconSize} />
                          }
                          sx={quietOutlinedActionButtonSx}
                          variant="outlined"
                        >
                          {t('records.openRelationshipSelector')}
                        </Button>
                      )}
                    </>
                  }
                  gap={compact ? 0.5 : 1}
                  ids={selectedIds}
                  singleLine={compact}
                  labels={selectionLabels}
                  linkToRecords={linkToRecords}
                  onRemove={
                    disabled
                      ? undefined
                      : (id) =>
                          onChange(
                            selectedIds
                              .filter((selectedId) => selectedId !== id)
                              .join(RELATIONSHIP_ID_JOINER),
                          )
                  }
                />
                {preview && (
                  <RelatedRecordPreviewDetails
                    label={previewLabel}
                    preview={preview}
                  />
                )}
              </Stack>
            ),
          },
          input: {
            inputComponent: RelationshipFieldInput,
            startAdornment: compact ? undefined : relationshipAdornment,
            sx: compact ? compactRelationshipInputSx : relationshipInputSx,
          },
          inputLabel: { shrink: true },
        }}
      />
      {pickerDialog}
      {quickCreateDrawer}
    </>
  );
};
