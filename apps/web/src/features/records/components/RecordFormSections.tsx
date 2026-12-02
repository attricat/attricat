import {
  Alert,
  Box,
  Button,
  Link,
  Skeleton,
  Stack,
  Typography,
} from '@mui/material';
import { PencilIcon } from 'lucide-react';
import type { ComponentProps, ReactNode, RefObject } from 'react';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../../components/ApiErrorAlert';
import { FormActionBar } from '../../../components/FormActionBar';
import {
  FormErrorSummary,
  type FormErrorSummaryItem,
} from '../../../components/FormErrorSummary';
import { RouterLink } from '../../../components/RouterLink';
import { lexiconText } from '../../lexicon/lexicon';
import { VIEW_EDIT_LAYOUT_SPACING } from '../../views/constants';
import type { BlueprintWithAttributes } from '../api';
import { fieldSkeletons, recordFormPadding } from '../constants';
import {
  recordFormStatusKinds,
  type RecordFormStatusKind,
  type recordFormStatus,
} from '../recordFormStatus';
import { conflictingRecordId } from '../uniqueKeyConflict';

const submitShortcut = 'Control+Enter Meta+Enter';

// Errors stand out once a save was attempted; what is merely left to do stays
// neutral.
const statusColors = {
  [recordFormStatusKinds.errors]: 'error',
  [recordFormStatusKinds.required]: 'text.secondary',
  [recordFormStatusKinds.confirm]: 'text.secondary',
} as const satisfies Record<RecordFormStatusKind, string>;
const statusLabelKeys = {
  [recordFormStatusKinds.errors]: 'records.fieldsNeedAttention',
  [recordFormStatusKinds.required]: 'records.requiredFieldsLeft',
  [recordFormStatusKinds.confirm]: 'records.changesToConfirm',
} as const satisfies Record<RecordFormStatusKind, string>;

/**
 * What stops the form from saving: the fields and confirmations that need
 * attention once a save was attempted, the server's error and the form's own.
 */
export const RecordFormErrors = ({
  error,
  errorItems,
  formError,
  onSelect,
  ref,
  submitAttempted,
  violations,
}: {
  error: Error | null | undefined;
  errorItems: readonly FormErrorSummaryItem[];
  formError: string | undefined;
  onSelect: (id: string) => void;
  ref: RefObject<HTMLDivElement | null>;
  submitAttempted: boolean;
  violations: ComponentProps<typeof ApiErrorAlert>['violations'];
}) => {
  const { t } = useTranslation();
  const showSummary = submitAttempted && errorItems.length > 0;
  if (!error && !formError && !showSummary) return null;
  const conflictingId = conflictingRecordId(error);
  return (
    <Stack ref={ref} spacing={2} sx={{ outline: 'none' }} tabIndex={-1}>
      {showSummary && (
        <FormErrorSummary
          errors={errorItems}
          onSelect={onSelect}
          title={t('records.fieldsNeedAttention', {
            count: errorItems.length,
          })}
        />
      )}
      {error && <ApiErrorAlert error={error} violations={violations} />}
      {conflictingId && (
        // A new tab keeps this form and its values.
        <RouterLink
          params={{ recordId: conflictingId }}
          rel="noopener"
          target="_blank"
          to="/records/$recordId"
        >
          {t('records.openConflictingRecord')}
        </RouterLink>
      )}
      {formError && <Alert severity="error">{formError}</Alert>}
    </Stack>
  );
};

/**
 * The blueprint of the new record: a picker until one is chosen, then its
 * name with a way to choose another, and placeholders while it loads.
 */
export const RecordFormBlueprintChoice = ({
  blueprint,
  busy,
  isLoading,
  onChange,
  picker,
}: {
  blueprint: BlueprintWithAttributes | undefined;
  busy: boolean;
  isLoading: boolean;
  /** Chooses another blueprint; none when the blueprint cannot change. */
  onChange: (() => void) | undefined;
  /** The picker shown before a blueprint is chosen. */
  picker: ReactNode;
}) => {
  const { t } = useTranslation();
  if (!blueprint)
    return (
      <>
        {picker}
        {isLoading && (
          // Holds the form's place while its fields load.
          <Stack aria-busy spacing={VIEW_EDIT_LAYOUT_SPACING}>
            {fieldSkeletons.map((key) => (
              <Skeleton height={40} key={key} variant="rounded" />
            ))}
          </Stack>
        )}
      </>
    );
  if (!onChange) return null;
  return (
    <Box sx={{ alignItems: 'center', display: 'flex', gap: 1 }}>
      <Typography>
        {t('records.blueprintChosen', {
          blueprint: lexiconText(blueprint.blueprint.name),
        })}
      </Typography>
      <Button
        disabled={busy}
        onClick={onChange}
        size="small"
        startIcon={<PencilIcon />}
      >
        {t('records.changeBlueprint')}
      </Button>
    </Box>
  );
};

/** Names what still blocks saving and goes to the first of it. */
export const RecordFormStatusLink = ({
  onReveal,
  status,
}: {
  onReveal: (id: string) => void;
  status: NonNullable<ReturnType<typeof recordFormStatus>>;
}) => {
  const { t } = useTranslation();
  return (
    <Link
      color={statusColors[status.kind]}
      component="button"
      onClick={() => {
        if (status.target) onReveal(status.target);
      }}
      type="button"
      variant="body2"
    >
      {t(statusLabelKeys[status.kind], { count: status.count })}
    </Link>
  );
};

/** The form's actions, with how many fields changed and what blocks saving. */
export const RecordFormActions = ({
  addAnotherLabel,
  busy,
  changedCount,
  extraActions,
  isLoadingBlueprint,
  isSubmitting,
  onAddAnother,
  onCancel,
  status,
  submitLabel,
}: {
  /** Saves and starts another record; none hides the button. */
  addAnotherLabel: string | undefined;
  busy: boolean;
  changedCount: number;
  extraActions: ReactNode;
  isLoadingBlueprint: boolean;
  isSubmitting: boolean;
  onAddAnother: () => void;
  onCancel: () => void;
  status: ReactNode;
  submitLabel: ReactNode;
}) => {
  const { t } = useTranslation();
  return (
    <FormActionBar inset={recordFormPadding} status={status}>
      {changedCount > 0 && (
        <Typography
          color="textSecondary"
          sx={{ alignSelf: 'center' }}
          variant="body2"
        >
          {t('records.fieldsChanged', { count: changedCount })}
        </Typography>
      )}
      {extraActions}
      <Button disabled={busy} onClick={onCancel}>
        {t('common.cancel')}
      </Button>
      {addAnotherLabel && (
        <Button disabled={busy} onClick={onAddAnother} variant="outlined">
          {addAnotherLabel}
        </Button>
      )}
      <Button
        aria-keyshortcuts={submitShortcut}
        disabled={busy}
        type="submit"
        variant="contained"
      >
        {isLoadingBlueprint
          ? t('records.loadingBlueprint')
          : isSubmitting
            ? t('records.saving')
            : submitLabel}
      </Button>
    </FormActionBar>
  );
};
