import { ExtensionUi } from '../../extensions/ExtensionUi';
import { hostIconComponent } from '../../extensions/hostIcons';
import {
  recordTabContributions,
  recordTabKey,
  type RecordTabContext,
} from '../../extensions/recordTabs';
import { useContributionTitle } from '../../extensions/contributionTitle';
import { useExtensionRuntime } from '../../extensions/useExtensionRuntime';
import { type AttricatRecord } from '../api';
import { type RecordPreviewTabKey } from '../constants';
import {
  outletCapacities,
  supportedOutletContextVersion,
} from '../../extensions/constants';

/** The tabs extensions add to a record, loaded for its blueprint revision. */
export const useRecordExtensionTabs = ({
  blueprintCode,
  contextId,
  openedTabs,
  record,
  recordId,
}: {
  blueprintCode: string | undefined;
  contextId: string | undefined;
  /** Tabs opened so far; only they mount their frame. */
  openedTabs: ReadonlySet<RecordPreviewTabKey>;
  record: AttricatRecord | undefined;
  recordId: string;
}) => {
  const extensionScope = record && {
    blueprintId: record.blueprint_id,
    blueprintVersion: record.blueprint_version,
  };
  const extensionRuntime = useExtensionRuntime(extensionScope);
  const extensionTabContext: RecordTabContext | undefined = record && {
    context_version: supportedOutletContextVersion,
    record_id: recordId,
    context_id: contextId,
    blueprint_id: record.blueprint_id,
    blueprint_version: record.blueprint_version,
  };
  const contributionTitle = useContributionTitle();
  // Tabs extensions add after the built-in ones; those beyond the bar's
  // capacity wait in its More menu.
  return extensionTabContext
    ? recordTabContributions(extensionRuntime.data, blueprintCode).map(
        (contribution, index) => {
          const key = recordTabKey(contribution.extension_id, contribution.id);
          return {
            key,
            icon: hostIconComponent(contribution.icon),
            label: contributionTitle(contribution),
            overflow: index >= outletCapacities.recordTabs,
            content: openedTabs.has(key) && (
              <ExtensionUi
                contribution={contribution}
                context={extensionTabContext}
                // A new release is a new frame or Worker mount.
                key={contribution.release_id}
              />
            ),
          };
        },
      )
    : [];
};
