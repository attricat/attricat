import { Alert, Box, Button, Drawer, Stack, Typography } from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { useId, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { CloseIconButton } from '../../../components/CloseIconButton';
import { useToast } from '../../../components/useToast';
import { errorMessage } from '../../../api/errors';
import { lexiconText } from '../../lexicon/lexicon';
import { blueprintByCodeOptions } from '../queryOptions';
import {
  quickCreateFieldCodes,
  quickCreateInitialValues,
  quickCreateLayout,
} from '../quickCreate';
import type { RecordSearchFilter } from '../schemas';
import { conflictingRecordId } from '../uniqueKeyConflict';
import { RecordCreateForm } from './RecordCreateForm';
import type { RelationshipTargetFilter } from './relationshipScope';
import { QuickCreateAllowedContext } from './quickCreateContext';

/** Width of the drawer with the quick form, and with the full form. */
const QUICK_DRAWER_WIDTH = 520;
const FULL_DRAWER_WIDTH = 960;

export type QuickCreateRequest = {
  blueprint: string;
  /** What the person typed while searching for a target. */
  query?: string;
  /** The relationship's `target_scope` filters, filled in on the new record. */
  targetFilters?: readonly RelationshipTargetFilter[];
  /** The relationship's `picker_filter`; exact values are filled in. */
  targetValueFilters?: readonly RecordSearchFilter[];
};

/**
 * Creates a record of another blueprint without leaving the form that
 * needs it, such as the target of a relationship. Starts with the
 * blueprint's quick-create fields and can grow to its full form, keeping
 * what was entered. Hands back the new record's ID, or an existing one's
 * when a unique value is already taken and the person chooses it.
 */
export const QuickCreateRecordDrawer = ({
  request,
  onClose,
  onCreated,
}: {
  /** Opens the drawer; null closes it. */
  request: QuickCreateRequest | null;
  onClose: () => void;
  onCreated: (recordId: string) => void;
}) => {
  const titleId = useId();
  return (
    <Drawer
      anchor="right"
      // Entered values are only discarded on purpose, with Cancel or Close.
      onClose={(_event, reason) => {
        if (reason !== 'backdropClick') onClose();
      }}
      open={request !== null}
      slotProps={{
        paper: {
          'aria-labelledby': titleId,
          'aria-modal': true,
          role: 'dialog',
        },
      }}
      // Opens over the relationship picker dialog that asked for it.
      sx={{ zIndex: (theme) => theme.zIndex.modal + 1 }}
    >
      {request && (
        // React events bubble through the portal to the form that opened
        // the drawer; its submit and shortcuts must not see this form's.
        <Box
          onKeyDown={(event) => {
            if (event.key !== 'Escape') event.stopPropagation();
          }}
          onSubmit={(event) => event.stopPropagation()}
          sx={{ height: '100%' }}
        >
          <QuickCreateBody
            // Each request starts a fresh form.
            key={JSON.stringify(request)}
            onClose={onClose}
            onCreated={onCreated}
            request={request}
            titleId={titleId}
          />
        </Box>
      )}
    </Drawer>
  );
};

const QuickCreateBody = ({
  request,
  onClose,
  onCreated,
  titleId,
}: {
  request: QuickCreateRequest;
  onClose: () => void;
  onCreated: (recordId: string) => void;
  titleId: string;
}) => {
  const { t } = useTranslation();
  const { show } = useToast();
  const [full, setFull] = useState(false);
  const [conflictId, setConflictId] = useState<string>();
  const blueprint = useQuery(blueprintByCodeOptions(request.blueprint));
  const prepared = useMemo(() => {
    if (!blueprint.data) return undefined;
    const { values, fixed } = quickCreateInitialValues({
      blueprint: blueprint.data,
      query: request.query,
      targetFilters: request.targetFilters,
      targetValueFilters: request.targetValueFilters,
    });
    const codes = quickCreateFieldCodes(blueprint.data, fixed);
    return {
      values,
      layout: codes.length > 0 ? quickCreateLayout(codes) : undefined,
    };
  }, [blueprint.data, request]);
  // Without quick fields the drawer starts with the full form.
  const showsFull = full || (prepared !== undefined && !prepared.layout);
  const blueprintName = blueprint.data
    ? lexiconText(blueprint.data.blueprint.name)
    : request.blueprint;
  return (
    <Stack
      sx={{
        height: '100%',
        width: {
          xs: '100vw',
          sm: showsFull
            ? `min(${FULL_DRAWER_WIDTH}px, 90vw)`
            : QUICK_DRAWER_WIDTH,
        },
      }}
    >
      <Stack
        direction="row"
        sx={{ alignItems: 'center', gap: 1, px: 3, pt: 2, pb: 1 }}
      >
        <Typography component="h2" id={titleId} sx={{ flex: 1 }} variant="h6">
          {t('records.quickCreate.title', { blueprint: blueprintName })}
        </Typography>
        <CloseIconButton label={t('common.close')} onClick={onClose} />
      </Stack>
      <Box sx={{ flex: 1, minHeight: 0, overflowY: 'auto', px: 1, pb: 1 }}>
        {blueprint.error && (
          <Alert severity="error" sx={{ mx: 2 }}>
            {errorMessage(blueprint.error)}
          </Alert>
        )}
        {prepared && blueprint.data && (
          // Fields inside offer to pick existing records only.
          <QuickCreateAllowedContext value={false}>
            <RecordCreateForm
              blueprint={blueprint.data}
              blueprintCode={request.blueprint}
              extraActions={
                prepared.layout && (
                  <Button onClick={() => setFull((current) => !current)}>
                    {full
                      ? t('records.quickCreate.showFewerFields')
                      : t('records.quickCreate.openFullForm')}
                  </Button>
                )
              }
              initialValues={prepared.values}
              layout={showsFull ? undefined : prepared.layout}
              lockedBlueprint
              onCancel={onClose}
              onCreateError={(error) =>
                setConflictId(conflictingRecordId(error))
              }
              onCreated={(record) => {
                show({
                  message: t('records.recordCreatedForPicker'),
                  severity: 'success',
                });
                onCreated(record.id);
              }}
            >
              {conflictId && (
                <Alert
                  action={
                    <Button
                      color="inherit"
                      onClick={() => onCreated(conflictId)}
                      size="small"
                    >
                      {t('records.quickCreate.useExisting')}
                    </Button>
                  }
                  severity="info"
                >
                  {t('records.quickCreate.alreadyExists', {
                    blueprint: blueprintName,
                  })}
                </Alert>
              )}
            </RecordCreateForm>
          </QuickCreateAllowedContext>
        )}
      </Box>
    </Stack>
  );
};
