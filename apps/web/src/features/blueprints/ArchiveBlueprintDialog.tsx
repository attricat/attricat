import { Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { z } from 'zod';
import { ApiRequestError } from '../../api/request';
import type { ApiErrorCode } from '../../api/errors';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { formatList } from '../../i18n/listFormat';
import { lexiconText } from '../lexicon/lexicon';
import type { Blueprint } from './schemas';

const blueprintInUseErrorCode = 'blueprint_in_use' satisfies ApiErrorCode;
const blueprintInUseDetailsSchema = z.object({
  blueprints: z.array(z.string()),
});

/** The codes of the blueprints that keep `error`'s blueprint from archiving. */
const blockingBlueprints = (error: Error | null) => {
  if (
    !(error instanceof ApiRequestError) ||
    error.code !== blueprintInUseErrorCode
  ) {
    return [];
  }
  return (
    blueprintInUseDetailsSchema.safeParse(error.details).data?.blueprints ?? []
  );
};

/** Confirms archiving a blueprint, or restoring one already archived. */
export const ArchiveBlueprintDialog = ({
  archived,
  blueprint,
  error,
  isPending,
  onClose,
  onConfirm,
  open,
}: {
  /** Whether the blueprint is archived now, so the dialog restores it. */
  archived: boolean;
  blueprint: Blueprint;
  error: Error | null;
  isPending: boolean;
  onClose: () => void;
  onConfirm: () => void;
  open: boolean;
}) => {
  const { t } = useTranslation();
  const name = lexiconText(blueprint.name);
  const blocking = blockingBlueprints(error);
  const copy = archived
    ? {
        confirm: t('blueprints.restore'),
        pending: t('blueprints.restoring'),
        title: t('blueprints.restoreBlueprintTitle'),
        description: t('blueprints.restoreBlueprintDescription', { name }),
      }
    : {
        confirm: t('blueprints.archive'),
        pending: t('blueprints.archiving'),
        title: t('blueprints.archiveBlueprintTitle'),
        description: t('blueprints.archiveBlueprintDescription', { name }),
      };
  return (
    <ConfirmDialog
      confirmLabel={isPending ? copy.pending : copy.confirm}
      destructive={!archived}
      error={error}
      isPending={isPending}
      maxWidth="sm"
      onClose={onClose}
      onConfirm={onConfirm}
      open={open}
      title={copy.title}
    >
      {copy.description}
      {blocking.length > 0 && (
        <Typography sx={{ mt: 2 }}>
          {t('blueprints.blueprintUsedBy', {
            blueprints: formatList(blocking),
          })}
        </Typography>
      )}
    </ConfirmDialog>
  );
};
