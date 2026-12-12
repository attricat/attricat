import type { ExtensionContribution } from '../../extensions/api';
import { hostIconComponent } from '../../extensions/hostIcons';
import {
  recordTabContributions,
  recordTabKey,
  type RecordTabContext,
} from '../../extensions/recordTabs';
import { useContributionTitle } from '../../extensions/contributionTitle';
import { useExtensionRuntime } from '../../extensions/useExtensionRuntime';
import { type AttricatRecord } from '../api';
import { supportedOutletContextVersion } from '../../extensions/constants';
import type { RecordExtensionTab } from './RecordExtensionTabs';

/**
 * The tabs extensions add to a record, loaded for its blueprint revision, in
 * the order its `views.detail` lists them, and the context their frames get.
 */
export const useRecordExtensionTabs = ({
  blueprintCode,
  contextId,
  record,
  recordId,
}: {
  blueprintCode: string | undefined;
  contextId: string | undefined;
  record: AttricatRecord | undefined;
  recordId: string;
}): {
  tabs: RecordExtensionTab[];
  context: RecordTabContext | undefined;
  /** Which tabs the record has is not known yet. */
  pending: boolean;
} => {
  const extensionScope = record && {
    blueprintId: record.blueprint_id,
    blueprintVersion: record.blueprint_version,
  };
  const extensionRuntime = useExtensionRuntime(extensionScope);
  const contributionTitle = useContributionTitle();
  const context: RecordTabContext | undefined = record && {
    context_version: supportedOutletContextVersion,
    record_id: recordId,
    context_id: contextId,
    blueprint_id: record.blueprint_id,
    blueprint_version: record.blueprint_version,
  };
  const tab = (contribution: ExtensionContribution): RecordExtensionTab => ({
    key: recordTabKey(contribution.extension_id, contribution.id),
    icon: hostIconComponent(contribution.icon),
    label: contributionTitle(contribution),
    contribution,
  });
  return {
    tabs: record
      ? recordTabContributions(extensionRuntime.data, blueprintCode).map(tab)
      : [],
    context,
    pending: !record || extensionRuntime.isPending,
  };
};
