import { Tooltip } from '@mui/material';
import { ChevronDownIcon } from 'lucide-react';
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

type Props = {
  disabled: boolean;
  /** Extension actions for the selection, rendered as menu items. */
  extensionActions?: ReactNode;
  onSaveAsSearch: () => void;
  onSendToAgent: () => void;
};

export const ExplorerSelectionActionsMenu = ({
  disabled,
  extensionActions,
  onSaveAsSearch,
  onSendToAgent,
}: Props) => {
  const { t } = useTranslation();
  const canSendToAgent = useCan(capabilities.agentsRun);
  const agentsUnavailableReason = useAgentsUnavailableReason();
  const { anchor, close, open } = useActionMenuAnchor();

  return (
    <ActionsMenu
      anchor={anchor}
      buttonProps={{
        disabled,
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
      <ActionMenuCloseContext value={close}>
        {extensionActions}
      </ActionMenuCloseContext>
    </ActionsMenu>
  );
};
