import { Link } from '@tanstack/react-router';
import { Alert, Button, Chip, Stack, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import {
  ArchiveIcon,
  ArchiveRestoreIcon,
  CircleArrowUpIcon,
  PencilIcon,
  SendIcon,
} from 'lucide-react';
import { PageHeader } from '../../components/PageHeader';
import { revisionStatuses } from '../../api/revisionStatus';
import { RevisionStatusChip } from '../../components/RevisionStatusChip';
import { Timestamp } from '../../time/Timestamp';
import type { Blueprint } from './schemas';
import { BlueprintIcon } from '../../components/systemIcons';
import { lexiconText } from '../lexicon/lexicon';
import { useCanOn } from '../auth/useCan';
import { capabilities, accessTargetKinds } from '../auth/capabilities';
import { blueprintKindLabel } from './constants';

export const BlueprintDetailHeader = ({
  archived,
  onArchive,
  blueprint,
  canStartSafeMigration,
  migrationActive,
  migrationStatusKnown,
  onMigrate,
  onPublish,
  hasPublishedRevision,
  holdsRecords,
  onPublishRecords,
}: {
  /**
   * Whether the blueprint is archived, so it takes no new records;
   * undefined while unknown, which hides the archive action.
   */
  archived: boolean | undefined;
  /** Opens the dialog that archives the blueprint, or restores it. */
  onArchive: () => void;
  blueprint: Blueprint;
  canStartSafeMigration: boolean;
  migrationActive: boolean;
  migrationStatusKnown: boolean;
  onMigrate: () => void;
  onPublish: () => void;
  /** Whether a revision records can be on exists, even under a newer draft. */
  hasPublishedRevision: boolean;
  /** False for a mixin, whose attributes live on other blueprints' records. */
  holdsRecords: boolean;
  onPublishRecords: () => void;
}) => {
  const { t } = useTranslation();
  const canEdit = useCanOn(
    capabilities.blueprintsWrite,
    accessTargetKinds.blueprint,
    blueprint.id,
  );
  const canPublish = useCanOn(
    capabilities.blueprintsPublish,
    accessTargetKinds.blueprint,
    blueprint.id,
  );
  const canPublishRecords = useCanOn(
    capabilities.recordsPublish,
    accessTargetKinds.blueprint,
    blueprint.id,
  );
  return (
    <>
      <PageHeader
        actions={
          <Stack direction="row" spacing={1}>
            {canEdit && (
              <Link
                params={{
                  blueprintId: blueprint.id,
                  version: String(blueprint.version),
                }}
                to="/manage/blueprints/$blueprintId/revisions/$version/new"
              >
                <Button startIcon={<PencilIcon />} variant="outlined">
                  {t('blueprints.editBlueprint')}
                </Button>
              </Link>
            )}
            {canPublish && blueprint.status === revisionStatuses.draft && (
              <Button
                color="primary"
                onClick={onPublish}
                startIcon={<SendIcon />}
                variant="contained"
              >
                {t('blueprints.publish')}
              </Button>
            )}
            {holdsRecords && canPublishRecords && hasPublishedRevision && (
              <Button
                onClick={onPublishRecords}
                startIcon={<SendIcon />}
                variant="outlined"
              >
                {t('blueprints.publishRecords')}
              </Button>
            )}
            {holdsRecords &&
              canPublish &&
              canStartSafeMigration &&
              // A newer draft is where the blueprint is going next, so
              // records wait for it rather than moving now.
              blueprint.status === revisionStatuses.published && (
                <Button
                  disabled={!migrationStatusKnown || migrationActive}
                  onClick={onMigrate}
                  startIcon={<CircleArrowUpIcon />}
                  variant="contained"
                >
                  {migrationActive
                    ? t('blueprints.migrationInProgress')
                    : t('blueprints.migrateCompatibleRecords')}
                </Button>
              )}
            {holdsRecords && canPublish && archived !== undefined && (
              <Button
                onClick={onArchive}
                startIcon={archived ? <ArchiveRestoreIcon /> : <ArchiveIcon />}
                variant="outlined"
              >
                {archived ? t('blueprints.restore') : t('blueprints.archive')}
              </Button>
            )}
          </Stack>
        }
        eyebrow={t('blueprints.blueprint')}
        icon={BlueprintIcon}
        title={lexiconText(blueprint.name)}
      />
      <Stack direction="row" spacing={1} sx={{ flexWrap: 'wrap', mt: 1 }}>
        <Chip label={blueprint.code} variant="outlined" />
        <Chip
          label={blueprintKindLabel(t, blueprint.kind)}
          variant="outlined"
        />
        <RevisionStatusChip status={blueprint.status} />
        {archived && <Chip label={t('blueprints.archived')} />}
        <Chip
          label={t('blueprints.latestVersion', { version: blueprint.version })}
        />
      </Stack>
      <Typography color="textSecondary" sx={{ mt: 1.5 }}>
        {t('blueprints.updated')}:{' '}
        <Timestamp
          fallback={t('blueprints.notPublished')}
          value={blueprint.updated_at}
        />
      </Typography>
      {archived && (
        <Alert severity="info" sx={{ mt: 2 }}>
          {t('blueprints.archivedNotice')}
        </Alert>
      )}
    </>
  );
};
