import { useEffect, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import {
  AgentIcon,
  CommentIcon,
  ExportIcon,
  RecordControlIcon,
  RuleIcon,
  SystemTagIcon,
} from '../../../components/systemIcons';
import { RecordConversationsPanel } from '../../agents/RecordConversationsPanel';
import { RecordExportStatusPanel } from '../../extension-exports/RecordExportStatusPanel';
import { LazyRecordCommentsPanel } from '../../record-comments/LazyRecordCommentsPanel';
import { loadRecordCommentsPanel } from '../../record-comments/loadRecordCommentsPanel';
import { useRecordCommentCount } from '../../record-comments/useRecordCommentCount';
import { RecordFindingsPanel } from '../../rules/RecordFindingsPanel';
import type { AttricatRecord, Attribute } from '../api';
import { recordPreviewTabs } from '../constants';
import { useHasRecordControls } from '../useHasRecordControls';
import { RecordControlsPanel } from './RecordControlsPanel';
import type { RecordPreviewTab } from './RecordPreviewTabs';
import { RecordSystemAnnotationsPanel } from './RecordSystemAnnotationsPanel';

/** The built-in tabs beside a record's values, once the record has loaded. */
export const useRecordSideTabs = ({
  attributes,
  canAskAgent,
  contexts,
  onOpenAgent,
  onRevealField,
  record,
  recordId,
  showComments,
  systemMetadata,
  systemTags,
}: {
  attributes: Attribute[] | undefined;
  canAskAgent: boolean;
  contexts: readonly { code: string; id: string }[] | undefined;
  /** Opens a conversation, or starts a new one with `null`. */
  onOpenAgent: (conversationId: string | null) => void;
  onRevealField: (code: string, contextCodes: readonly string[]) => void;
  record: AttricatRecord | undefined;
  recordId: string;
  showComments: boolean;
  systemMetadata: Record<string, unknown> | undefined;
  systemTags: readonly string[];
}): RecordPreviewTab[] => {
  const { t } = useTranslation();
  const commentCount = useRecordCommentCount(recordId, showComments);
  const hasRecordControls = useHasRecordControls(recordId);
  const contextCodes = useMemo(
    () =>
      new Map((contexts ?? []).map((context) => [context.id, context.code])),
    [contexts],
  );
  // The comments chunk downloads while the record loads.
  useEffect(() => {
    if (showComments) void loadRecordCommentsPanel();
  }, [showComments]);
  if (!record) return [];
  return [
    ...(showComments
      ? [
          {
            key: recordPreviewTabs.comments,
            icon: CommentIcon,
            label: t('comments.title'),
            count: commentCount.data,
            countLoading: commentCount.isLoading,
            content: (
              <LazyRecordCommentsPanel key={recordId} recordId={recordId} />
            ),
          },
        ]
      : []),
    {
      key: recordPreviewTabs.dataQuality,
      icon: RuleIcon,
      label: t('rules.recordFindings.title'),
      content: (
        <RecordFindingsPanel
          attributes={attributes}
          blueprintId={record.blueprint_id}
          blueprintVersion={record.blueprint_version}
          contextCodes={contexts?.map((context) => context.code)}
          onRevealField={onRevealField}
          recordId={recordId}
        />
      ),
    },
    ...(canAskAgent
      ? [
          {
            key: recordPreviewTabs.conversations,
            icon: AgentIcon,
            label: t('records.agentConversations.title'),
            content: (
              <RecordConversationsPanel
                key={recordId}
                contextCodes={contextCodes}
                onOpen={onOpenAgent}
                onStart={() => onOpenAgent(null)}
                recordId={recordId}
              />
            ),
          },
        ]
      : []),
    ...(hasRecordControls
      ? [
          {
            key: recordPreviewTabs.recordControl,
            icon: RecordControlIcon,
            label: t('records.recordControls.title'),
            content: (
              <RecordControlsPanel
                attributes={attributes ?? []}
                recordId={recordId}
              />
            ),
          },
        ]
      : []),
    {
      key: recordPreviewTabs.systemAnnotations,
      icon: SystemTagIcon,
      label: t('records.systemAnnotations.title'),
      content: (
        <RecordSystemAnnotationsPanel
          metadata={systemMetadata ?? {}}
          tags={systemTags}
        />
      ),
    },
    {
      key: recordPreviewTabs.exports,
      icon: ExportIcon,
      label: t('extensionExports.recordTab'),
      content: <RecordExportStatusPanel recordId={recordId} />,
    },
  ];
};
