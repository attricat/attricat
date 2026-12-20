import { Tooltip } from '@mui/material';
import { ChevronDownIcon, Trash2Icon } from 'lucide-react';
import { type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { ActionsMenu } from '../../components/ActionsMenu';
import { AgentIcon, SavedSearchIcon } from '../../components/systemIcons';
import { useAgentsUnavailableReason } from '../agents/useAgentsUnavailableReason';
import { useCan } from '../auth/useCan';
import { capabilities } from '../auth/capabilities';
import { ActionMenuCloseContext } from '../extensions/actions';
import { ActionMenuItem } from '../../components/ActionMenuItem';
import { useActionMenuAnchor } from '../extensions/useActionMenuAnchor';
import { ExportRecordsMenuItem } from '../record-imports/ExportRecordsMenuItem';
import type { RecordSearchScope } from '../records/api';

type Props = {
  /** Extension actions for the selection, rendered as menu items. */
  extensionActions?: ReactNode;
  /** A search for exactly the selected records, to save them as CSV. */
  exportScope?: RecordSearchScope;
  /** Deletes the selection; left out when the person may not delete. */
  onDelete?: () => void;
  onSaveAsSearch: () => void;
  onSendToAgent: () => void;
  selectedCount: number;
};

export const ExplorerSelectionActionsMenu = ({
  extensionActions,
  exportScope,
  onDelete,
  onSaveAsSearch,
  onSendToAgent,
  selectedCount,
}: Props) => {
  const { t } = useTranslation();
  const canSendToAgent = useCan(capabilities.agentsRun);
  const agentsUnavailableReason = useAgentsUnavailableReason();
  const { anchor, close, open } = useActionMenuAnchor();

  return (
    <ActionsMenu
      anchor={anchor}
      buttonProps={{
        endIcon: <ChevronDownIcon />,
        variant: 'contained',
      }}
      label={t('explorer.selectionActions')}
      onClose={close}
      onOpen={open}
    >
      {canSendToAgent &&
        (agentsUnavailableReason ? (
          // A wrapper would hide an enabled item from arrow-key navigation.
          <Tooltip placement="left" title={agentsUnavailableReason}>
            <span>
              <ActionMenuItem disabled icon={AgentIcon}>
                {t('explorer.sendToAgentConversation')}
              </ActionMenuItem>
            </span>
          </Tooltip>
        ) : (
          <ActionMenuItem
            icon={AgentIcon}
            onClick={() => {
              close();
              onSendToAgent();
            }}
          >
            {t('explorer.sendToAgentConversation')}
          </ActionMenuItem>
        ))}
      <ActionMenuItem
        icon={SavedSearchIcon}
        onClick={() => {
          close();
          onSaveAsSearch();
        }}
      >
        {t('explorer.saveSelectionAsSearch')}
      </ActionMenuItem>
      {exportScope && (
        <ExportRecordsMenuItem onDone={close} scope={exportScope} selection />
      )}
      <ActionMenuCloseContext value={close}>
        {extensionActions}
      </ActionMenuCloseContext>
      {onDelete && (
        <ActionMenuItem
          icon={Trash2Icon}
          onClick={() => {
            close();
            onDelete();
          }}
          tone="destructive"
        >
          {t('records.deleteRecords', { count: selectedCount })}
        </ActionMenuItem>
      )}
    </ActionsMenu>
  );
};
