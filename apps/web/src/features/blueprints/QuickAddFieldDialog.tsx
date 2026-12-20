import {
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogContentText,
  DialogTitle,
} from '@mui/material';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { revisionStatuses } from '../../api/revisionStatus';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { LoadingSpinner } from '../../components/LoadingState';
import { RouterButton } from '../../components/RouterLink';
import { useToast } from '../../components/useToast';
import { invalidateRecordSearches } from '../records/invalidateRecord';
import {
  AddAttributeDialog,
  type NewAttribute,
} from '../visual-editor/components/AddAttributeDialog';
import { withNewAttribute } from '../visual-editor/newAttribute';
import { parseVisualBlueprint } from '../visual-editor/visualModel';
import { invalidateBlueprintLists } from './invalidateBlueprints';
import { blueprintQueryKeys } from './queryKeys';
import {
  blueprintRevisionListOptions,
  blueprintRevisionOptions,
} from './queryOptions';
import { publishAndMigrate, quickAddMigrations } from './quickAddField';

/**
 * Adds a field to a blueprint from where its records are browsed: one dialog
 * saves the next revision, publishes it and moves the existing records to
 * it. A new field is optional here, so the move is never blocked by it; a
 * blueprint with an unpublished draft is sent to its editor instead, where
 * that draft can be finished or discarded first.
 */
export const QuickAddFieldDialog = ({
  blueprintId,
  onClose,
}: {
  blueprintId: string;
  onClose: () => void;
}) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const { show } = useToast();
  const revisions = useQuery(blueprintRevisionListOptions(blueprintId));
  const latest = revisions.data?.[0];
  const hasDraft = latest?.status === revisionStatuses.draft;
  const revision = useQuery(
    blueprintRevisionOptions(
      hasDraft ? undefined : blueprintId,
      hasDraft ? undefined : latest?.version,
    ),
  );
  const definition = revision.data?.blueprint.definition;
  const parsed = useMemo(
    () => (definition ? parseVisualBlueprint(definition) : undefined),
    [definition],
  );
  const blueprint = parsed && 'blueprint' in parsed ? parsed.blueprint : null;
  const takenCodes = useMemo(
    () => new Set((revision.data?.attributes ?? []).map(({ code }) => code)),
    [revision.data],
  );

  const add = useMutation({
    // The toast below says what happened to the records.
    meta: { toast: false },
    mutationFn: (attribute: NewAttribute) => {
      if (!definition || !blueprint) throw new Error('blueprint not loaded');
      return publishAndMigrate(
        blueprintId,
        withNewAttribute(definition, blueprint, attribute, {
          showInTable: true,
        }),
      );
    },
    onSettled: () =>
      Promise.all([
        invalidateBlueprintLists(client, blueprintId),
        client.invalidateQueries({
          queryKey: blueprintQueryKeys.migrationBatches(blueprintId),
        }),
        invalidateRecordSearches(client),
      ]),
    onSuccess: ({ migration }, attribute) => {
      show({
        message: t(`blueprints.quickAdd.${migration}`, {
          field: attribute.name,
        }),
        severity:
          migration === quickAddMigrations.blocked ? 'warning' : 'success',
      });
      onClose();
    },
  });

  if (blueprint && !hasDraft)
    return (
      <AddAttributeDialog
        // Requiring a value would leave existing records unable to move.
        canRequire={false}
        description={t('blueprints.quickAdd.description')}
        error={add.error}
        isPending={add.isPending}
        onAdd={(attribute) => add.mutate(attribute)}
        onClose={onClose}
        submitLabel={t(
          add.isPending
            ? 'blueprints.quickAdd.adding'
            : 'blueprints.quickAdd.submit',
        )}
        takenCodes={takenCodes}
        title={t('blueprints.quickAdd.title')}
      />
    );

  const loading = revisions.isPending || (!hasDraft && revision.isPending);
  return (
    <Dialog fullWidth maxWidth="xs" onClose={onClose} open>
      <DialogTitle>{t('blueprints.quickAdd.title')}</DialogTitle>
      <DialogContent>
        {loading ? (
          <LoadingSpinner label={t('blueprints.quickAdd.loading')} />
        ) : (
          <>
            <ApiErrorAlert error={revisions.error ?? revision.error} />
            <DialogContentText>
              {t(
                hasDraft
                  ? 'blueprints.quickAdd.hasDraft'
                  : 'blueprints.quickAdd.unreadable',
              )}
            </DialogContentText>
          </>
        )}
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>{t('common.cancel')}</Button>
        <RouterButton
          params={{ blueprintId }}
          to="/manage/blueprints/$blueprintId"
          variant="contained"
        >
          {t('blueprints.quickAdd.openBlueprint')}
        </RouterButton>
      </DialogActions>
    </Dialog>
  );
};
