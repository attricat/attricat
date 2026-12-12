import { tabClasses, tabsClasses, type Theme } from '@mui/material';

/**
 * A strip of tabs nested in a page's section, bordered rather than
 * underlined. The line under the strip is drawn by the unselected tabs and a
 * filler after them, so the selected tab opens into the panel on any
 * background.
 */
export const borderedTabsProps = {
  slotProps: { indicator: { sx: { display: 'none' } } },
  sx: {
    borderBottom: 0,
    [`& .${tabsClasses.list}::after`]: {
      borderBottom: 1,
      borderColor: 'divider',
      content: '""',
      flexGrow: 1,
    },
  },
} as const;

/** One tab of a bordered strip. */
export const borderedTabSx = {
  bgcolor: 'action.hover',
  border: 1,
  borderColor: 'divider',
  borderTopLeftRadius: (theme: Theme) => theme.shape.borderRadius,
  borderTopRightRadius: (theme: Theme) => theme.shape.borderRadius,
  '& + &': { borderLeft: 0 },
  [`&.${tabClasses.selected}`]: {
    bgcolor: 'transparent',
    borderBottomColor: 'transparent',
  },
};
