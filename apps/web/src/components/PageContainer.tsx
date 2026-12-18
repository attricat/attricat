import { Container } from '@mui/material';
import type { ReactNode } from 'react';
import { pageGutter } from './pageGutter';

export const PageContainer = ({
  children,
  maxWidth = false,
}: {
  children: ReactNode;
  maxWidth?: false | 'sm' | 'md' | 'lg' | 'xl';
}) => (
  <Container
    disableGutters
    maxWidth={maxWidth}
    sx={{ ml: 0, mr: 'auto', px: pageGutter.x, py: pageGutter.y }}
  >
    {children}
  </Container>
);
