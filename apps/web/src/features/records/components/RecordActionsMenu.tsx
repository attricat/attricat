import {
  CircleArrowUpIcon,
  CopyIcon,
  GlobeIcon,
  InfoIcon,
  PlusIcon,
  RefreshCwIcon,
  RotateCcwIcon,
  SendIcon,
  Trash2Icon,
  Undo2Icon,
} from 'lucide-react';
import { Divider } from '@mui/material';
import { type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { ActionsMenu } from '../../../components/ActionsMenu';
import { RouterMenuItem } from '../../../components/RouterLink';
import { useCopyToClipboard } from '../../../components/useCopyToClipboard';
import {
  ActionMenuItem,
  ActionMenuItemContent,
} from '../../../components/ActionMenuItem';
import { lexiconText } from '../../lexicon/lexicon';
import {
  AgentIcon,
  AuditLogIcon,
  BlueprintIcon,
  RecordIdIcon,
} from '../../../components/systemIcons';
import { publicationStatuses } from '../constants';
import { publicationReadinessText } from '../checkViolations';
import type { RecordPublications } from './useRecordPublications';
import { ActionMenuCloseContext } from '../../extensions/actions';
import { useActionMenuAnchor } from '../../extensions/useActionMenuAnchor';
import { mayCreate, useCreatableBlueprints } from '../creatable';
import type { ViewDefinition } from '../../views/schemas';
import { useLinkedCreateItems } from '../useLinkedCreateItems';
import { useFieldDetailsStore } from '../fieldDetails';

/**
 * The record's Actions menu: history, asking an agent, its blueprint, copying,
 * creating (another record, or one linking here as `views.linked_create`
 * declares), extension actions, publishing and deleting.
 */
export const RecordActionsMenu = ({
  agentsUnavailableReason,
  blueprint,
  canCreate,
  canDelete,
  canWrite,
  extensionActions,
  onDelete,
  onAskAgent,
  onDuplicate,
  onReverse,
  publications,
  recordId,
  schemaOutdated,
}: {
  /** Why agents cannot run; disables asking and says so. */
  agentsUnavailableReason?: string;
  /**
   * The record's blueprint, to open and to create another record of; its
   * `linked_create` view offers to create records linking here.
   */
  blueprint?: {
    id: string;
    code: string;
    name: string;
    views?: Record<string, ViewDefinition>;
  };
  /** The caller may create records in the workspace. */
  canCreate: boolean;
  canDelete: boolean;
  /** The caller may change this record (duplicate it or upgrade its blueprint). */
  canWrite: boolean;
  /** Opens the agent panel; given when the caller may ask about the record. */
  onAskAgent?: () => void;
  onDelete: () => void;
  /** Absent when the record's blueprint does not allow duplicates. */
  onDuplicate?: () => void;
  /** Reverses a movement record; given when the record can be reversed. */
  onReverse?: () => void;
  /** Extension header actions, rendered as menu items. */
  extensionActions?: ReactNode;
  /** Publishes or withdraws the record; given when the caller may publish. */
  publications?: RecordPublications;
  recordId: string;
  schemaOutdated?: boolean;
}) => {
  const { t } = useTranslation();
  const { anchor, close, open } = useActionMenuAnchor();
  const copyText = useCopyToClipboard();
  const fieldDetails = useFieldDetailsStore();
  // A blueprint with nothing to fill in, such as a stock level, has no
  // create form to open.
  const creatable = useCreatableBlueprints(
    blueprint ? [blueprint.code] : [],
    canCreate,
  );
  const linkedCreateItems = useLinkedCreateItems({
    canCreate,
    recordId,
    views: blueprint?.views,
  });
  const choose = (action: () => void) => () => {
    close();
    action();
  };
  const publication = publications?.publication;
  const notReady = publications?.readiness?.ready === false;
  const readinessText =
    publications?.readiness && publicationReadinessText(publications.readiness);
  const notReadyChannels = publications?.notReadyChannels ?? [];
  return (
    <ActionsMenu
      anchor={anchor}
      // Extension actions load with the page, so their item is ready when
      // the menu opens.
      keepMounted
      label={t('records.recordActions')}
      onClose={close}
      onOpen={open}
    >
      <RouterMenuItem
        onClick={close}
        params={{ recordId }}
        to="/records/$recordId/changes"
      >
        <ActionMenuItemContent icon={AuditLogIcon}>
          {t('records.changes')}
        </ActionMenuItemContent>
      </RouterMenuItem>
      {onAskAgent && (
        <ActionMenuItem
          disabled={Boolean(agentsUnavailableReason)}
          icon={AgentIcon}
          onClick={choose(onAskAgent)}
          secondary={agentsUnavailableReason}
        >
          {t('records.askAboutRecord')}
        </ActionMenuItem>
      )}
      {blueprint && (
        <RouterMenuItem
          onClick={close}
          params={{ blueprintId: blueprint.id }}
          to="/manage/blueprints/$blueprintId"
        >
          <ActionMenuItemContent icon={BlueprintIcon}>
            {t('records.openBlueprint', {
              name: lexiconText(blueprint.name),
            })}
          </ActionMenuItemContent>
        </RouterMenuItem>
      )}
      <ActionMenuItem
        icon={RecordIdIcon}
        onClick={choose(() => void copyText(recordId))}
      >
        {t('records.copyRecordId')}
      </ActionMenuItem>
      {/* Remembered for every record: the buttons are for blueprint work. */}
      <ActionMenuItem
        icon={InfoIcon}
        onClick={choose(() => fieldDetails.setShown(!fieldDetails.shown))}
      >
        {t(
          fieldDetails.shown
            ? 'records.hideFieldDetails'
            : 'records.showFieldDetails',
        )}
      </ActionMenuItem>
      {/* Duplicating creates a record, which needs a workspace grant. */}
      {canCreate && onDuplicate && (
        <ActionMenuItem icon={CopyIcon} onClick={choose(onDuplicate)}>
          {t('records.duplicateRecord')}
        </ActionMenuItem>
      )}
      {/* A reversal is a new record that moves the amount back. */}
      {canCreate && onReverse && (
        <ActionMenuItem
          icon={RotateCcwIcon}
          onClick={choose(onReverse)}
          tone="reversal"
        >
          {t('records.reverseRecord')}
        </ActionMenuItem>
      )}
      {canCreate && blueprint && mayCreate(creatable, blueprint.code) && (
        <RouterMenuItem
          onClick={close}
          search={{ blueprint: blueprint.code }}
          to="/records/new"
        >
          <ActionMenuItemContent icon={PlusIcon}>
            {t('records.createAnother', {
              blueprint: lexiconText(blueprint.name),
            })}
          </ActionMenuItemContent>
        </RouterMenuItem>
      )}
      {linkedCreateItems.map((item) => (
        <RouterMenuItem
          key={item.key}
          onClick={close}
          search={item.search}
          to="/records/new"
        >
          <ActionMenuItemContent icon={PlusIcon}>
            {item.label}
          </ActionMenuItemContent>
        </RouterMenuItem>
      ))}
      {canWrite && schemaOutdated && (
        <RouterMenuItem
          onClick={close}
          params={{ recordId }}
          to="/records/$recordId/migrate"
        >
          <ActionMenuItemContent icon={CircleArrowUpIcon}>
            {t('records.upgradeBlueprint')}
          </ActionMenuItemContent>
        </RouterMenuItem>
      )}
      <ActionMenuCloseContext value={close}>
        {extensionActions}
      </ActionMenuCloseContext>
      {publications && <Divider />}
      {publications && publication && (
        <ActionMenuItem
          disabled={publications.isPending || notReady}
          icon={
            publication.status === publicationStatuses.notPublished
              ? SendIcon
              : RefreshCwIcon
          }
          onClick={choose(publications.publish)}
          secondary={notReady ? readinessText : undefined}
        >
          {publication.status === publicationStatuses.notPublished
            ? t('records.publish')
            : t('records.republish')}
        </ActionMenuItem>
      )}
      {publications && (
        <ActionMenuItem
          disabled={publications.isPending || notReadyChannels.length > 0}
          icon={GlobeIcon}
          onClick={choose(publications.publishAll)}
          secondary={
            notReadyChannels.length > 0
              ? t('records.publication.channelsNotReady', {
                  channels: notReadyChannels
                    .map((channel) => channel.context_code)
                    .join(', '),
                })
              : undefined
          }
        >
          {t('records.publishAllChannels')}
        </ActionMenuItem>
      )}
      {publications &&
        publication?.status === publicationStatuses.published && (
          <ActionMenuItem
            disabled={publications.isPending}
            icon={Undo2Icon}
            onClick={choose(publications.unpublish)}
            tone="reversal"
          >
            {t('records.unpublish')}
          </ActionMenuItem>
        )}
      {canDelete && <Divider />}
      {canDelete && (
        <ActionMenuItem
          icon={Trash2Icon}
          onClick={choose(onDelete)}
          tone="destructive"
        >
          {t('records.deleteRecord')}
        </ActionMenuItem>
      )}
    </ActionsMenu>
  );
};
