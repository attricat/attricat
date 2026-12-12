import { Box, Tab, Tabs } from '@mui/material';
import type { LucideIcon } from 'lucide-react';
import { useId } from 'react';
import { compactIconSize } from '../../../components/iconSizes';
import type { ExtensionContribution } from '../../extensions/api';
import { ExtensionUi } from '../../extensions/ExtensionUi';
import type {
  ExtensionRecordTabKey,
  RecordTabContext,
} from '../../extensions/recordTabs';
import {
  borderedTabSx,
  borderedTabsProps,
} from '../../views/components/borderedTabs';
import { VIEW_TAB_PANEL_SPACING } from '../../views/constants';

/** A tab an extension adds to a record. */
export type RecordExtensionTab = {
  key: ExtensionRecordTabKey;
  icon: LucideIcon;
  label: string;
  contribution: ExtensionContribution;
};

/**
 * The record's extensions tab: a subtab per contribution, or just the
 * contribution when there is one. A frame mounts once its subtab is first
 * opened and then stays mounted, like the record's other tabs.
 */
export const RecordExtensionTabs = ({
  context,
  onChange,
  opened,
  tabs,
  value,
}: {
  context: RecordTabContext;
  onChange: (key: ExtensionRecordTabKey) => void;
  /** Subtabs opened so far; only they mount their frame. */
  opened: ReadonlySet<string>;
  tabs: readonly RecordExtensionTab[];
  /** The selected subtab; the first one when it is not available. */
  value: string | undefined;
}) => {
  const id = useId();
  if (tabs.length === 0) return null;
  const selected = tabs.some((tab) => tab.key === value) ? value : tabs[0].key;
  const strip = tabs.length > 1;
  return (
    <>
      {strip && (
        <Tabs
          {...borderedTabsProps}
          onChange={(_, next: ExtensionRecordTabKey) => onChange(next)}
          value={selected}
          variant="scrollable"
        >
          {tabs.map((tab) => (
            <Tab
              aria-controls={`${id}-tabpanel-${tab.key}`}
              icon={<tab.icon aria-hidden size={compactIconSize} />}
              iconPosition="start"
              id={`${id}-tab-${tab.key}`}
              key={tab.key}
              label={tab.label}
              sx={borderedTabSx}
              value={tab.key}
            />
          ))}
        </Tabs>
      )}
      {tabs.map((tab) => (
        <Box
          aria-labelledby={strip ? `${id}-tab-${tab.key}` : undefined}
          hidden={tab.key !== selected}
          id={`${id}-tabpanel-${tab.key}`}
          key={tab.key}
          role={strip ? 'tabpanel' : undefined}
          sx={strip ? { pt: VIEW_TAB_PANEL_SPACING } : undefined}
        >
          {opened.has(tab.key) && (
            <ExtensionUi
              contribution={tab.contribution}
              context={context}
              // A new release is a new frame or Worker mount.
              key={tab.contribution.release_id}
            />
          )}
        </Box>
      ))}
    </>
  );
};
