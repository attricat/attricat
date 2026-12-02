import { useQueryClient } from '@tanstack/react-query';
import { useCallback, useEffect, useRef, useState } from 'react';
import { isExtensionRecordTabKey } from '../../extensions/recordTabs';
import { commentsSectionId } from '../../record-comments/constants';
import { useFieldReveal } from '../../views/fieldReveal';
import { recordPreviewTabs, type RecordPreviewTabKey } from '../constants';
import { refreshRecordTab } from '../refreshRecordTab';

/**
 * The record preview's selected tab: one a link or the page asks for, the
 * Data tab when a field is revealed, and extension tabs mounted once opened.
 */
export const useRecordPreviewTabs = ({
  onTabChange,
  recordId,
  requestedTab,
  showComments,
}: {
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
  // A link to the comments opens their tab.
  const [tab, setTab] = useState<RecordPreviewTabKey>(() =>
    showComments && window.location.hash === `#${commentsSectionId}`
      ? recordPreviewTabs.comments
      : (requestedTab ?? recordPreviewTabs.data),
  );
  // A new request, such as an extension leading to its tab, opens that tab.
  const [shownRequest, setShownRequest] = useState(requestedTab);
  if (requestedTab !== shownRequest) {
    setShownRequest(requestedTab);
    setTab(requestedTab ?? recordPreviewTabs.data);
  }
  // Extension tabs mount their frame once first opened, then stay mounted
  // like every other tab.
  const [openedExtensionTabs, setOpenedExtensionTabs] = useState<
    ReadonlySet<RecordPreviewTabKey>
  >(() => new Set());
  if (isExtensionRecordTabKey(tab) && !openedExtensionTabs.has(tab))
    setOpenedExtensionTabs(new Set(openedExtensionTabs).add(tab));
  // Fields live in the Data tab, whichever tab leads to one.
  const revealField = useCallback(
    (code: string) => {
      setTab(recordPreviewTabs.data);
      revealFieldInForm(code);
    },
    [revealFieldInForm],
  );
  // Revealing a field, which can happen while rendering, opens Data without
  // going through openTab, so the address catches up here.
  useEffect(() => {
    if (
      tab === recordPreviewTabs.data &&
      requestedTab !== undefined &&
      requestedTab !== recordPreviewTabs.data
    )
      onTabChange?.(tab);
  }, [onTabChange, requestedTab, tab]);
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
    openedExtensionTabs,
    revealField,
    revealRequest,
    showTab,
    tab,
    tabPanelRef,
  };
};
