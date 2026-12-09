import {
  blueprintRevisionOptions,
  blueprintRevisionListOptions,
} from './queryOptions';
import { revisionStatuses } from '../../api/revisionStatus';
import { useQuery } from '@tanstack/react-query';
import { Box, Tab, Tabs } from '@mui/material';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  CircleArrowUpIcon,
  GitCompareArrowsIcon,
  HistoryIcon,
  InfoIcon,
} from 'lucide-react';
import { compactIconSize } from '../../components/iconSizes';
import { useResourcePageTitle } from '../../app/useResourcePageTitle';
import { PageContainer } from '../../components/PageContainer';
import { useTabAccessibility } from '../../components/useTabAccessibility';
import { ExtensionOutlet } from '../extensions/ExtensionOutlet';
import { BlueprintDetailHeader } from './BlueprintDetailHeader';
import { BlueprintRevisionComparison } from './BlueprintRevisionComparison';
import { BlueprintVersionMetadata } from './BlueprintVersionMetadata';
import {
  archiveRemovalDisposition,
  blueprintDetailTabs,
  blueprintKinds,
  type BlueprintDetailTab,
  blueprintDetailTabNames,
  type BlueprintDetailTabName,
} from './constants';
import { MigrationBatchStatus } from './MigrationBatchStatus';
import { MigrationBlockersAlert } from './MigrationBlockersAlert';
import { PublishBlueprintDialog } from './PublishBlueprintDialog';
import { PublishBlueprintRecordsDialog } from './PublishBlueprintRecordsDialog';
import { RevisionHistory } from './RevisionHistory';
import { SafeMigrationDialog } from './SafeMigrationDialog';
import { useBlueprintDetailActions } from './useBlueprintDetailActions';
import { useBlueprintArchive } from './useBlueprintArchive';
import { ArchiveBlueprintDialog } from './ArchiveBlueprintDialog';
import { useBlueprintRevisionComparison } from './useBlueprintRevisionComparison';
import { useSafeBlueprintMigration } from './useSafeBlueprintMigration';
import { lexiconText } from '../lexicon/lexicon';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { notFoundError } from '../../api/errors';
import {
  extensionOutlets,
  supportedOutletContextVersion,
} from '../extensions/constants';
import { LoadingState } from '../../components/LoadingState';
import { RuleWarningsAlert } from '../rules/RuleWarningsAlert';
import { ReferenceWarningsAlert } from './ReferenceWarningsAlert';

type BlueprintDetailDialog =
  'archive' | 'publish' | 'publishRecords' | 'safeMigration';

export const BlueprintDetailPage = ({
  blueprintId,
  highlightedAttribute,
  initialTab = blueprintDetailTabNames.metadata,
  metadataVersion: requestedVersion,
}: {
  blueprintId: string;
  /** The code of an attribute to point out in the metadata. */
  highlightedAttribute?: string;
  /** The tab shown first, such as Migrations when linked from progress. */
  initialTab?: BlueprintDetailTabName;
  /** The revision whose metadata to show instead of the one records use. */
  metadataVersion?: number;
}) => {
  const { t } = useTranslation();
  const tabId = useTabAccessibility();
  const [pageTab, setPageTab] = useState<BlueprintDetailTab>(
    blueprintDetailTabs[initialTab],
  );
  const [openDialog, setOpenDialog] = useState<BlueprintDetailDialog | null>(
    null,
  );
  const closeDialog = () => setOpenDialog(null);
  const { publish, publishRecords, safeMigration } = useBlueprintDetailActions(
    blueprintId,
    {
      onRecordsPublished: closeDialog,
      onMigrationStarted: () => {
        closeDialog();
        setPageTab(blueprintDetailTabs.migrations);
      },
      onPublished: closeDialog,
    },
  );
  const archive = useBlueprintArchive(blueprintId, { onChanged: closeDialog });
  // Each dialog shows its own failure, so a reopened dialog starts clean.
  const openActionDialog = (dialog: BlueprintDetailDialog) => {
    ({ archive: archive.change, publish, publishRecords, safeMigration })[
      dialog
    ].reset();
    setOpenDialog(dialog);
  };
  const revisions = useQuery(blueprintRevisionListOptions(blueprintId));
  const revisionItems = revisions.data ?? [];
  const comparison = useBlueprintRevisionComparison(blueprintId, revisionItems);
  const blueprint = revisionItems[0];
  // A mixin has no records of its own: the blueprints that include it do.
  const holdsRecords = blueprint?.kind !== blueprintKinds.mixin;
  const migration = useSafeBlueprintMigration(
    blueprintId,
    holdsRecords ? revisionItems : [],
    revisions.isSuccess && holdsRecords,
  );
  const shownTab =
    holdsRecords || pageTab !== blueprintDetailTabs.migrations
      ? pageTab
      : blueprintDetailTabs.metadata;
  // Metadata describes the version asked for, or else the one records use:
  // the latest published one, or the latest draft before any is published.
  const publishedRevision = revisionItems.find(
    (revision) => revision.status === revisionStatuses.published,
  );
  // A link can ask for a revision that is gone; then the usual one shows.
  const requested = revisionItems.some(
    ({ version }) => version === requestedVersion,
  )
    ? requestedVersion
    : undefined;
  const metadataVersion =
    requested ?? (publishedRevision ?? blueprint)?.version;
  const metadata = useQuery(
    blueprintRevisionOptions(blueprintId, metadataVersion),
  );
  const metadataRevision = metadata.data;
  useResourcePageTitle(
    blueprint && lexiconText(blueprint.name),
    t('navigation.blueprints'),
  );

  return (
    <PageContainer>
      {revisions.isPending && (
        <LoadingState>{t('blueprints.loadingBlueprint')}</LoadingState>
      )}
      {/* Every blueprint has a revision, so an empty list means none has
          this ID. */}
      <ApiErrorAlert
        error={
          revisions.error ??
          (revisions.isSuccess && !blueprint ? notFoundError() : null)
        }
      />
      {blueprint && (
        <>
          <BlueprintDetailHeader
            archived={archive.archived}
            archiveStatusKnown={archive.known}
            onArchive={() => openActionDialog('archive')}
            blueprint={blueprint}
            hasPublishedRevision={publishedRevision !== undefined}
            holdsRecords={holdsRecords}
            canStartSafeMigration={migration.canStart}
            migrationActive={migration.currentVersionMigrationActive}
            migrationStatusKnown={migration.migrationBatches.isSuccess}
            onMigrate={() => openActionDialog('safeMigration')}
            onPublish={() => openActionDialog('publish')}
            onPublishRecords={() => openActionDialog('publishRecords')}
          />
          {publish.data && (
            <>
              <RuleWarningsAlert
                sx={{ mt: 2 }}
                version={publish.data.blueprint.version}
                warnings={publish.data.rule_warnings}
              />
              <ReferenceWarningsAlert
                sx={{ mt: 2 }}
                version={publish.data.blueprint.version}
                warnings={publish.data.reference_warnings}
              />
            </>
          )}
          {migration.wasEvaluated && !migration.canStart && (
            <MigrationBlockersAlert blockers={migration.blockers} />
          )}
          <Box component="aside" sx={{ mt: 3 }}>
            <ExtensionOutlet
              context={{
                context_version: supportedOutletContextVersion,
                blueprint_id: blueprint.id,
                blueprint_version: blueprint.version,
              }}
              outlet={extensionOutlets.blueprintPanel}
            />
          </Box>
          <Tabs
            allowScrollButtonsMobile
            onChange={(_, value: BlueprintDetailTab) => setPageTab(value)}
            scrollButtons="auto"
            sx={{ mt: 3 }}
            value={shownTab}
            variant="scrollable"
          >
            <Tab
              {...tabId.tab(blueprintDetailTabs.metadata)}
              icon={<InfoIcon aria-hidden size={compactIconSize} />}
              label={t('blueprints.versionMetadata', {
                version: metadataVersion,
              })}
            />
            <Tab
              {...tabId.tab(blueprintDetailTabs.revisionHistory)}
              icon={<HistoryIcon aria-hidden size={compactIconSize} />}
              label={t('blueprints.revisionHistory')}
            />
            <Tab
              {...tabId.tab(blueprintDetailTabs.compareDefinitions)}
              icon={<GitCompareArrowsIcon aria-hidden size={compactIconSize} />}
              label={t('blueprints.compareDefinitions')}
            />
            {holdsRecords && (
              <Tab
                {...tabId.tab(blueprintDetailTabs.migrations)}
                icon={<CircleArrowUpIcon aria-hidden size={compactIconSize} />}
                label={t('blueprints.migrations')}
              />
            )}
          </Tabs>
          {shownTab === blueprintDetailTabs.metadata && (
            <Box {...tabId.panel(blueprintDetailTabs.metadata)}>
              {metadata.isPending && (
                <LoadingState>{t('blueprints.loadingBlueprint')}</LoadingState>
              )}
              <ApiErrorAlert error={metadata.error} />
              {metadataRevision && (
                <>
                  <BlueprintVersionMetadata
                    blueprint={metadataRevision}
                    highlightedAttribute={highlightedAttribute}
                  />
                  <Box component="aside" sx={{ mt: 3 }}>
                    <ExtensionOutlet
                      context={{
                        context_version: supportedOutletContextVersion,
                        blueprint_id: metadataRevision.blueprint.id,
                        blueprint_version: metadataRevision.blueprint.version,
                      }}
                      outlet={extensionOutlets.blueprintDetailPanel}
                    />
                  </Box>
                </>
              )}
            </Box>
          )}
          {shownTab === blueprintDetailTabs.revisionHistory && (
            <Box {...tabId.panel(blueprintDetailTabs.revisionHistory)}>
              <RevisionHistory
                blueprintId={blueprintId}
                revisions={revisionItems}
              />
            </Box>
          )}
          {shownTab === blueprintDetailTabs.compareDefinitions && (
            <BlueprintRevisionComparison
              {...tabId.panel(blueprintDetailTabs.compareDefinitions)}
              comparison={comparison}
              revisions={revisionItems}
            />
          )}
          {shownTab === blueprintDetailTabs.migrations && (
            <Box {...tabId.panel(blueprintDetailTabs.migrations)}>
              <MigrationBatchStatus batches={migration.migrationBatches} />
            </Box>
          )}
          <PublishBlueprintRecordsDialog
            // Records are on published revisions, not on a newer draft.
            blueprint={publishedRevision ?? blueprint}
            error={publishRecords.error}
            isPending={publishRecords.isPending}
            onClose={closeDialog}
            onConfirm={(contextId) =>
              publishRecords.mutate({
                version: (publishedRevision ?? blueprint).version,
                contextId,
              })
            }
            open={openDialog === 'publishRecords'}
          />
          <SafeMigrationDialog
            error={safeMigration.error}
            impact={migration.impact}
            isPending={safeMigration.isPending}
            onClose={closeDialog}
            onConfirm={() =>
              migration.targetVersion !== undefined &&
              safeMigration.mutate({
                version: migration.targetVersion,
                removalDisposition: migration.impact
                  ?.requires_removal_disposition
                  ? archiveRemovalDisposition
                  : undefined,
              })
            }
            open={openDialog === 'safeMigration'}
            sourceVersion={migration.sourceVersion}
            targetVersion={migration.targetVersion}
          />
          <PublishBlueprintDialog
            blueprint={blueprint}
            error={publish.error}
            isPending={publish.isPending}
            onClose={closeDialog}
            onConfirm={() => publish.mutate(blueprint.version)}
            open={openDialog === 'publish'}
          />
          <ArchiveBlueprintDialog
            archived={archive.archived}
            blueprint={blueprint}
            error={archive.change.error}
            isPending={archive.change.isPending}
            onClose={closeDialog}
            onConfirm={() => archive.change.mutate(!archive.archived)}
            open={openDialog === 'archive'}
          />
        </>
      )}
    </PageContainer>
  );
};
