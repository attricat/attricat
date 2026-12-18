import {
  Alert,
  AlertTitle,
  Box,
  Checkbox,
  FormControlLabel,
  Typography,
} from '@mui/material';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ApiRequestError } from '../../api/request';
import type { ApiErrorCode } from '../../api/errors';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { LoadingState } from '../../components/LoadingState';
import { useToast } from '../../components/useToast';
import { undoApplication } from './api';
import { undoQueryKeyPart } from './queryKeys';
import { undoPreviewOptions } from './queryOptions';
import type { UndoPreview } from './schemas';

/** The workspace changed while the dialog was open. */
const undoChangedErrorCode =
  'solution_pack_undo_changed' satisfies ApiErrorCode;

const names = (packs: UndoPreview['packs']) =>
  packs.map(({ name }) => name).join(', ');

const UndoPreviewDetails = ({ preview }: { preview: UndoPreview }) => {
  const { t } = useTranslation();
  if (preview.blockers.length > 0)
    return (
      <Alert severity="warning">
        <AlertTitle>{t('solutions.undoBlocked')}</AlertTitle>
        <Box component="ul" sx={{ my: 0, pl: 3 }}>
          {preview.blockers.map(({ count, items, kind }) => (
            <li key={kind}>
              {t(`solutions.undoBlockers.${kind}`, { count })}
              {items.length > 0 && ` ${items.join(', ')}`}
              {count > items.length && items.length > 0 && '…'}
            </li>
          ))}
        </Box>
      </Alert>
    );
  const changed = preview.resources.filter((resource) => resource.changed);
  const blueprints = preview.resources.filter(
    ({ kind }) => kind === 'blueprint',
  ).length;
  const { added_or_changed: added, sample } = preview.records;
  return (
    <>
      <Typography>
        {t('solutions.undoRemoves', { names: names(preview.packs) })}
      </Typography>
      <Box component="ul" sx={{ my: 1, pl: 3 }}>
        {blueprints > 0 && (
          <li>
            {t('solutions.resourceCounts.blueprint', { count: blueprints })}
          </li>
        )}
        {sample > 0 && (
          <li>
            {t('solutions.resourceCounts.sample_record', { count: sample })}
          </li>
        )}
        <li>{t('solutions.undoEverythingElse')}</li>
      </Box>
      {changed.length > 0 && (
        <Alert severity="warning" sx={{ mt: 1 }}>
          {t('solutions.undoChanged', {
            codes: changed.map(({ code }) => code).join(', '),
          })}
        </Alert>
      )}
      {added > 0 && (
        <Alert severity="error" sx={{ mt: 1 }}>
          {t('solutions.undoRecords', { count: added })}
        </Alert>
      )}
      {preview.kept_packs.length > 0 && (
        <Typography sx={{ mt: 1 }} variant="body2">
          {t('solutions.undoKeepsPacks', { names: names(preview.kept_packs) })}
        </Typography>
      )}
      {preview.kept_extensions.length > 0 && (
        <Typography sx={{ mt: 1 }} variant="body2">
          {t('solutions.undoKeepsExtensions', {
            extensions: preview.kept_extensions.join(', '),
          })}
        </Typography>
      )}
    </>
  );
};

/**
 * Shows exactly what undoing an installed pack removes, then removes it. When
 * the workspace changes meanwhile, the server refuses and the dialog shows
 * the new state for another look.
 */
export const UndoSolutionDialog = ({
  applicationId,
  onClose,
  onUndone,
}: {
  applicationId: string;
  onClose: () => void;
  onUndone?: () => void;
}) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const toast = useToast();
  const [includePrerequisites, setIncludePrerequisites] = useState(true);
  const [confirmed, setConfirmed] = useState<string>();
  const alone = useQuery(undoPreviewOptions(applicationId, false));
  const together = useQuery(undoPreviewOptions(applicationId, true));
  // Offered only when the pack brought others along that can go as well.
  const extra = together.data?.packs.slice(1) ?? [];
  const query = includePrerequisites ? together : alone;
  const preview = query.isFetching ? undefined : query.data;
  const undo = useMutation({
    mutationFn: undoApplication,
    meta: { toast: false },
    onError: (error) => {
      if (
        error instanceof ApiRequestError &&
        error.code === undoChangedErrorCode
      ) {
        void alone.refetch();
        void together.refetch();
      }
    },
    onSuccess: () => {
      toast.show({ message: t('solutions.undone'), severity: 'success' });
      onClose();
      onUndone?.();
      // The catalog, navigation, and settings may all have changed; the
      // previews are of what is gone now.
      void client.invalidateQueries({
        predicate: ({ queryKey }) => !queryKey.includes(undoQueryKeyPart),
      });
    },
  });
  const deletesRecords = (preview?.records.added_or_changed ?? 0) > 0;
  const blocked = (preview?.blockers.length ?? 0) > 0;
  return (
    <ConfirmDialog
      confirmDisabled={
        !preview ||
        blocked ||
        (deletesRecords && confirmed !== preview.fingerprint)
      }
      confirmLabel={t(undo.isPending ? 'solutions.undoing' : 'solutions.undo')}
      destructive
      error={undo.error ?? query.error}
      isPending={undo.isPending}
      maxWidth="sm"
      onClose={onClose}
      onConfirm={() => {
        if (preview)
          undo.mutate({
            fingerprint: preview.fingerprint,
            id: applicationId,
            includePrerequisites,
          });
      }}
      title={t('solutions.undoQuestion')}
    >
      {extra.length > 0 && (
        <FormControlLabel
          control={
            <Checkbox
              checked={includePrerequisites}
              disabled={undo.isPending}
              onChange={(_, checked) => setIncludePrerequisites(checked)}
            />
          }
          label={t('solutions.undoPrerequisites', { names: names(extra) })}
          sx={{ mb: 1 }}
        />
      )}
      {query.isFetching && (
        <LoadingState>{t('solutions.undoChecking')}</LoadingState>
      )}
      {preview && <UndoPreviewDetails preview={preview} />}
      {preview && deletesRecords && !blocked && (
        <FormControlLabel
          control={
            <Checkbox
              // Agreeing covers these records only, not ones added since.
              checked={confirmed === preview.fingerprint}
              disabled={undo.isPending}
              onChange={(_, checked) =>
                setConfirmed(checked ? preview.fingerprint : undefined)
              }
            />
          }
          label={t('solutions.undoConfirmRecords', {
            count: preview.records.added_or_changed,
          })}
          sx={{ mt: 1 }}
        />
      )}
    </ConfirmDialog>
  );
};
