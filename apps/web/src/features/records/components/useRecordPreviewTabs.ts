import { useQueryClient } from '@tanstack/react-query';
import { useCallback, useEffect, useRef, useState } from 'react';
import {
  isExtensionRecordTabKey,
  type ExtensionRecordTabKey,
} from '../../extensions/recordTabs';
import { commentsSectionId } from '../../record-comments/constants';
import { useFieldReveal } from '../../views/fieldReveal';
import { recordPreviewTabs, type RecordPreviewTabKey } from '../constants';
import { refreshRecordTab } from '../refreshRecordTab';

/**
 * The record preview's selected tab: one a link or the page asks for, else
 * the blueprint's default tab; the Data tab when a field is revealed, and
 * extension tabs mounted once opened.
 */
export const useRecordPreviewTabs = ({
  dataShown,
  defaultTab,
  onTabChange,
  recordId,
  requestedTab,
  showComments,
}: {
  /** The record page shows its Data tab, where fields are revealed. */
  dataShown: boolean;
  /** The tab shown until a link or person picks another. */
  defaultTab: RecordPreviewTabKey;
  onTabChange: ((key: RecordPreviewTabKey) => void) | undefined;
  recordId: string;
  requestedTab: RecordPreviewTabKey | undefined;
  showComments: boolean;
}) => {
  // Leads to a field from its save status, a connected field's diagnostics
  // or a data quality finding about it.
  const fieldsRef = useRef<HTMLDivElement>(null);
  const { request: revealRequest, reveal: revealFieldInForm } =
    useFieldReveal(fieldsRef);
  // A link to the comments opens their tab; no choice yet means the default.
  const [chosenTab, setTab] = useState<RecordPreviewTabKey | undefined>(() =>
    showComments && window.location.hash === `#${commentsSectionId}`
      ? recordPreviewTabs.comments
      : requestedTab,
  );
  // A new request, such as an extension leading to its tab, opens that tab.
  const [shownRequest, setShownRequest] = useState(requestedTab);
  if (requestedTab !== shownRequest) {
    setShownRequest(requestedTab);
    setTab(requestedTab);
  }
  // Without the Data tab, asking for it opens the default instead.
  const tab =
    chosenTab === undefined ||
    (chosenTab === recordPreviewTabs.data && !dataShown)
      ? defaultTab
      : chosenTab;
  // Extension tabs mount their frame once first opened, then stay mounted
  // like every other tab. The last one opened is where their tab reopens.
  const [openedExtensionTabs, setOpenedExtensionTabs] = useState<
    ReadonlySet<RecordPreviewTabKey>
  >(() => new Set());
  const [lastExtensionTab, setLastExtensionTab] =
    useState<ExtensionRecordTabKey>();
  if (isExtensionRecordTabKey(tab)) {
    if (!openedExtensionTabs.has(tab))
      setOpenedExtensionTabs(new Set(openedExtensionTabs).add(tab));
    if (lastExtensionTab !== tab) setLastExtensionTab(tab);
  }
  // Fields live in the Data tab, whichever tab leads to one; without it
  // there is nothing to reveal.
  const revealField = useCallback(
    (code: string) => {
      if (!dataShown) return;
      setTab(recordPreviewTabs.data);
      revealFieldInForm(code);
    },
    [dataShown, revealFieldInForm],
  );
  // Revealing a field, which can happen while rendering, opens Data without
  // going through openTab, so the address catches up here.
  useEffect(() => {
    if (
      chosenTab === recordPreviewTabs.data &&
      requestedTab !== undefined &&
      requestedTab !== recordPreviewTabs.data
    )
      onTabChange?.(chosenTab);
  }, [onTabChange, requestedTab, chosenTab]);
  const tabPanelRef = useRef<HTMLDivElement>(null);
  // Counts requests to bring the selected tab into view once it renders.
  const [tabReveal, setTabReveal] = useState(0);
  useEffect(() => {
    if (tabReveal === 0) return;
    const panel = tabPanelRef.current;
    panel?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    panel?.focus({ preventScroll: true });
  }, [tabReveal]);
  const client = useQueryClient();
  // Opening a tab reloads what it shows.
  const openTab = (key: RecordPreviewTabKey) => {
    setTab(key);
    onTabChange?.(key);
    void refreshRecordTab(client, recordId, key);
  };
  const showTab = (key: RecordPreviewTabKey) => {
    openTab(key);
    setTabReveal((count) => count + 1);
  };
  return {
    fieldsRef,
    openTab,
    lastExtensionTab,
    openedExtensionTabs,
    revealField,
    revealRequest,
    showTab,
    tab,
    tabPanelRef,
  };
};
