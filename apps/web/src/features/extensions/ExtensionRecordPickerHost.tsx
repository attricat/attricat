import { Alert, MenuItem, Stack, TextField } from '@mui/material';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { accessTargetKinds, capabilities } from '../auth/capabilities';
import { useAccess } from '../auth/useCan';
import { offeredBlueprints } from '../blueprints/archivedBlueprints';
import { defaultContextCode } from '../contexts/constants';
import { findDefaultContextId } from '../contexts/defaultContext';
import { contextListOptions } from '../contexts/queryOptions';
import { RecordContextPicker } from '../records/components/RecordContextPicker';
import { RelationshipAutocomplete } from '../records/components/RelationshipAutocomplete';
import { useRelationshipSelectionLabels } from '../records/components/useRelationshipSelectionLabels';
import {
  recordBlueprintsOptions,
  recordFormOptions,
  recordLabelOptions,
} from '../records/queryOptions';
import {
  useRecordPickerStore,
  type RecordPick,
  type RecordPickerBlueprint,
  type RecordPickerRequest,
} from './recordPickerStore';

/**
 * The blueprints the person may read records of, by name, leaving archived
 * ones out. Pending until both the list and the access check answer.
 */
const useReadableBlueprints = (enabled: boolean) => {
  const blueprints = useQuery({ ...recordBlueprintsOptions(), enabled });
  const offered = offeredBlueprints(blueprints.data ?? []);
  const access = useAccess(
    capabilities.recordsRead,
    accessTargetKinds.blueprint,
    offered.map((blueprint) => blueprint.id),
  );
  return {
    blueprints: offered
      .filter((blueprint) => access.can(blueprint.id))
      .sort((a, b) => a.name.localeCompare(b.name)),
    isPending: blueprints.isPending || access.isPending,
  };
};

/** The Default-context label Attricat shows for a record, or its ID. */
const fetchRecordLabel = async (
  queryClient: ReturnType<typeof useQueryClient>,
  recordId: string,
) => {
  const { items } = await queryClient.fetchQuery(recordLabelOptions(recordId));
  return (
    items.find((item) => item.id === recordId)?.display[defaultContextCode] ??
    recordId
  );
};

const RecordPickerDialog = ({
  onAnswer,
  request,
}: {
  onAnswer: (pick: RecordPick | null) => void;
  request: RecordPickerRequest;
}) => {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const readable = useReadableBlueprints(!request.blueprint);
  const [chosenBlueprint, setChosenBlueprint] =
    useState<RecordPickerBlueprint>();
  const blueprint = request.blueprint ?? chosenBlueprint;
  const [recordId, setRecordId] = useState<string>();
  const selectedIds = recordId ? [recordId] : [];
  const labels = useRelationshipSelectionLabels(selectedIds);
  const contexts = useQuery({
    ...contextListOptions(),
    enabled: request.context,
  });
  const [chosenContextId, setContextId] = useState<string>();
  const contextId = chosenContextId ?? findDefaultContextId(contexts.data);
  // Read in the person's session: a record they cannot read is refused here.
  const choose = useMutation({
    mutationFn: async (id: string): Promise<RecordPick> => {
      const [form, label] = await Promise.all([
        queryClient.fetchQuery(recordFormOptions(id)),
        fetchRecordLabel(queryClient, id),
      ]);
      const { blueprint } = form.blueprint;
      return {
        record_id: id,
        blueprint: {
          id: blueprint.id,
          code: blueprint.code,
          version: blueprint.version,
          name: blueprint.name,
        },
        label,
        ...(request.context && contextId ? { context_id: contextId } : {}),
      };
    },
    onSuccess: onAnswer,
  });
  const noBlueprints =
    !request.blueprint &&
    !readable.isPending &&
    readable.blueprints.length === 0;
  return (
    <ConfirmDialog
      confirmDisabled={!recordId || (request.context && !contextId)}
      confirmLabel={t('extensions.recordPicker.choose')}
      error={choose.error}
      isPending={choose.isPending}
      maxWidth="sm"
      onClose={() => onAnswer(null)}
      onConfirm={() => recordId && choose.mutate(recordId)}
      title={request.title ?? t('extensions.recordPicker.title')}
    >
      <Stack spacing={2} sx={{ pt: 1 }}>
        {!request.blueprint &&
          (noBlueprints ? (
            <Alert severity="info">
              {t('extensions.recordPicker.noBlueprints')}
            </Alert>
          ) : (
            <TextField
              disabled={readable.isPending}
              fullWidth
              label={t('extensions.recordPicker.blueprint')}
              onChange={(event) => {
                const next = readable.blueprints.find(
                  (item) => item.code === event.target.value,
                );
                setChosenBlueprint(
                  next && { id: next.id, code: next.code, name: next.name },
                );
                setRecordId(undefined);
              }}
              select
              value={chosenBlueprint?.code ?? ''}
            >
              {readable.blueprints.map((item) => (
                <MenuItem key={item.id} value={item.code}>
                  {item.name}
                </MenuItem>
              ))}
            </TextField>
          ))}
        {blueprint && (
          <RelationshipAutocomplete
            // A new blueprint starts a new search.
            key={blueprint.code}
            blueprintName={() => blueprint.name}
            compact={false}
            disabled={choose.isPending}
            label={t('extensions.recordPicker.record')}
            labels={labels}
            multiple={false}
            onChange={([id]) => setRecordId(id)}
            targets={[blueprint.code]}
            value={selectedIds}
          />
        )}
        {request.context && contextId && (
          <RecordContextPicker
            contexts={contexts.data ?? []}
            disabled={choose.isPending}
            onChange={setContextId}
            value={contextId}
          />
        )}
      </Stack>
    </ConfirmDialog>
  );
};

/**
 * Draws the record picker an extension opened with `records.pick`. Mounted
 * once in the application shell, like the action dialog host. MUI returns
 * focus to what had it before, the calling frame or native control.
 */
export const ExtensionRecordPickerHost = () => {
  const pending = useRecordPickerStore((state) => state.pending);
  const answer = useRecordPickerStore((state) => state.answer);
  if (!pending) return null;
  return <RecordPickerDialog onAnswer={answer} request={pending} />;
};
