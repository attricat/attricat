import { Box, Typography } from '@mui/material';
import type { LucideIcon } from 'lucide-react';
import { createElement, type ReactNode } from 'react';
import type { TagColor } from '../app/tagColors';
import { BlueprintTile } from './BlueprintTile';

export type PageTitleVariant = 'h2' | 'h3' | 'h4';

/** A blueprint whose tile leads a title; `name` is the name as shown. */
export type PageTitleBlueprint = {
  code: string;
  name: string;
  color?: TagColor;
};

// The page's h1, prefixed with the icon of the system concept it presents.
// The icon scales with the heading's font size and is hidden from assistive
// technology, so the accessible heading name is the title alone. A panel that
// presents another record beside the page uses `component="h2"`. A title about
// one blueprint's records leads with that blueprint's tile instead of the icon.
export const PageTitle = ({
  blueprint,
  children,
  component = 'h1',
  icon,
  variant = 'h3',
}: {
  blueprint?: PageTitleBlueprint;
  children: ReactNode;
  component?: 'h1' | 'h2';
  icon: LucideIcon;
  variant?: PageTitleVariant;
}) => (
  <Typography
    component={component}
    sx={{ alignItems: 'center', display: 'flex', gap: blueprint ? 3 : 1.5 }}
    variant={variant}
  >
    {blueprint ? (
      <BlueprintTile
        {...blueprint}
        size={variant === 'h4' ? 'navigation' : 'title'}
      />
    ) : (
      <Box
        component="span"
        sx={{ color: 'primary.main', display: 'inline-flex', flexShrink: 0 }}
      >
        {createElement(icon)}
      </Box>
    )}
    <span>{children}</span>
  </Typography>
);
