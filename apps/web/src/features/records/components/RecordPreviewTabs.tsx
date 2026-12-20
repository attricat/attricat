import { Box, CircularProgress, Paper, Stack, Tab, Tabs } from '@mui/material';
import { type LucideIcon } from 'lucide-react';
import { useId, type ReactNode, type Ref } from 'react';
import { useTranslation } from 'react-i18next';
import {
  captionIconSize,
  compactIconSize,
} from '../../../components/iconSizes';
import { type RecordPreviewTabKey } from '../constants';

export type RecordPreviewTab = {
  key: RecordPreviewTabKey;
  /** The system icon of the section's concept. */
  icon: LucideIcon;
  label: string;
  /** How many items the section holds, shown after its label. */
  count?: number;
  /** The count is loading; a tiny spinner holds its place. */
  countLoading?: boolean;
  content: ReactNode;
};

/**
 * A tab's label, followed by its count in parentheses when it has one, or by
 * a tiny spinner while the count loads.
 */
const TabLabel = ({
  count,
  countLoading,
  label,
}: Pick<RecordPreviewTab, 'count' | 'countLoading' | 'label'>) => {
  const { t } = useTranslation();
  if (countLoading)
    return (
      <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
        <span>{label}</span>
        {/* The tab keeps its name while the count loads. */}
        <CircularProgress aria-hidden size={captionIconSize} />
      </Stack>
    );
  return count ? t('records.tabWithCount', { label, count }) : label;
};

/**
 * Sections of a record, shown one at a time. Hidden panels stay mounted, so
 * a panel keeps following its data, and unsaved field edits and a comment
 * being written survive switching tabs.
 */
export const RecordPreviewTabs = ({
  compact = false,
  tabs,
  value,
  onChange,
  panelRef,
}: {
  /**
   * In a panel beside another page, only the selected tab shows its name:
   * the others show their icon and count, named by a tooltip, so every tab
   * fits without scrolling.
   */
  compact?: boolean;
  tabs: readonly RecordPreviewTab[];
  /** The selected tab; the first one is shown when it is not available. */
  value: RecordPreviewTabKey;
  onChange: (key: RecordPreviewTabKey) => void;
  /** The visible panel, focused when another control opens a tab. */
  panelRef?: Ref<HTMLDivElement>;
}) => {
  const { t } = useTranslation();
  const id = useId();
  if (tabs.length === 0) return null;
  const selected = tabs.some((tab) => tab.key === value) ? value : tabs[0].key;
  return (
    <Paper
      component="section"
      aria-label={t('records.recordTabs')}
      sx={{ mt: 3 }}
    >
      <Tabs
        onChange={(_, next: RecordPreviewTabKey) => onChange(next)}
        sx={{ px: { xs: 1, md: 2 } }}
        value={selected}
        variant="scrollable"
      >
        {tabs.map((tab) => {
          const iconOnly = compact && tab.key !== selected;
          return (
            <Tab
              aria-controls={`${id}-tabpanel-${tab.key}`}
              aria-label={
                iconOnly
                  ? tab.count
                    ? t('records.tabWithCount', {
                        label: tab.label,
                        count: tab.count,
                      })
                    : tab.label
                  : undefined
              }
              icon={<tab.icon aria-hidden size={compactIconSize} />}
              id={`${id}-tab-${tab.key}`}
              key={tab.key}
              label={
                iconOnly ? (
                  tab.count || undefined
                ) : (
                  <TabLabel
                    count={tab.count}
                    countLoading={tab.countLoading}
                    label={tab.label}
                  />
                )
              }
              sx={iconOnly ? { minWidth: 0 } : undefined}
              title={iconOnly ? tab.label : undefined}
              value={tab.key}
            />
          );
        })}
      </Tabs>
      {tabs.map((tab) => (
        <Box
          aria-labelledby={`${id}-tab-${tab.key}`}
          hidden={tab.key !== selected}
          id={`${id}-tabpanel-${tab.key}`}
          key={tab.key}
          ref={tab.key === selected ? panelRef : undefined}
          role="tabpanel"
          sx={{ p: { xs: 2, md: 3 } }}
          tabIndex={-1}
        >
          {tab.content}
        </Box>
      ))}
    </Paper>
  );
};
