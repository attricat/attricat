import { Box, Chip, Divider, Link, Stack, Typography } from '@mui/material';
import { Link as RouterLink } from '@tanstack/react-router';
import { EmptyState } from '../../../components/EmptyState';
import { compactIconSize } from '../../../components/iconSizes';
import type { HostIcon } from '../constants';
import { hostIconComponent, renderHostIcon } from '../hostIcons';
import { NativeDirectionContext, nativeDirections } from './nativeContexts';
import {
  type AdapterProps,
  text,
  flag,
  useFocusMethod,
} from './adapterSupport';

/** Theme spacing for each UI kit spacing step. */
// UI kit gaps in theme spacing units, which are 4px: xs 4px, sm 8px, md 16px,
// lg 24px, xl 32px. md leaves room for an outlined field's label, which sits
// above the field's box.
const spacing = { none: 0, xs: 1, sm: 2, md: 4, lg: 6, xl: 8 } as const;

const toneColors = {
  default: 'text.primary',
  muted: 'text.secondary',
  info: 'info.main',
  success: 'success.main',
  warning: 'warning.main',
  error: 'error.main',
} as const;

const badgeColors = {
  neutral: 'default',
  info: 'info',
  success: 'success',
  warning: 'warning',
  error: 'error',
} as const;

const alignments = {
  start: 'flex-start',
  center: 'center',
  end: 'flex-end',
  stretch: 'stretch',
  between: 'space-between',
} as const;

/** Heading levels within an outlet; the host's title sits above them. */
const headingVariants = { 1: 'h6', 2: 'subtitle1', 3: 'subtitle2' } as const;

const headingElements = { 1: 'h3', 2: 'h4', 3: 'h5' } as const;

export const StackAdapter = ({ props, children }: AdapterProps) => (
  <Stack
    direction={props.direction === 'horizontal' ? 'row' : 'column'}
    spacing={spacing[props.gap as keyof typeof spacing]}
    sx={{
      alignItems: alignments[props.align as keyof typeof alignments],
      flexWrap: flag(props.wrap) ? 'wrap' : 'nowrap',
      justifyContent: alignments[props.justify as keyof typeof alignments],
    }}
    useFlexGap
  >
    <NativeDirectionContext.Provider
      value={
        props.direction === 'horizontal'
          ? nativeDirections.horizontal
          : nativeDirections.vertical
      }
    >
      {children}
    </NativeDirectionContext.Provider>
  </Stack>
);

export const GridAdapter = ({ props, children }: AdapterProps) => (
  <Box
    sx={{
      display: 'grid',
      gap: spacing[props.gap as keyof typeof spacing],
      gridTemplateColumns: {
        xs: '1fr',
        sm: `repeat(${Number(props.columns)}, minmax(0, 1fr))`,
      },
    }}
  >
    {children}
  </Box>
);

export const DividerAdapter = () => <Divider />;

export const TextAdapter = ({ props, children }: AdapterProps) => (
  <Typography
    sx={{
      color: toneColors[props.tone as keyof typeof toneColors],
      fontFamily: flag(props.monospace) ? 'monospace' : undefined,
      fontWeight: props.emphasis === 'strong' ? 600 : undefined,
      whiteSpace: 'pre-wrap',
      overflowWrap: 'anywhere',
    }}
    variant={props.size === 'sm' ? 'body2' : 'body1'}
  >
    {children}
  </Typography>
);

export const HeadingAdapter = ({ props, children }: AdapterProps) => {
  const level = props.level as keyof typeof headingVariants;
  return (
    <Typography
      component={headingElements[level]}
      variant={headingVariants[level]}
    >
      {children}
    </Typography>
  );
};

export const BadgeAdapter = ({ props, children }: AdapterProps) => {
  const icon = text(props.icon) as HostIcon | undefined;
  return (
    <Chip
      color={badgeColors[props.tone as keyof typeof badgeColors]}
      icon={icon ? renderHostIcon(icon, compactIconSize) : undefined}
      label={children}
      size="small"
      variant="outlined"
    />
  );
};

export const LinkAdapter = ({
  props,
  children,
  provideMethods,
}: AdapterProps) => {
  const ref = useFocusMethod(provideMethods);
  const href = text(props.href) ?? '';
  // The receiver accepted only `https:` URLs and in-app paths.
  if (href.startsWith('/'))
    return (
      <Link
        component={RouterLink}
        ref={ref as React.Ref<HTMLAnchorElement>}
        to={href}
      >
        {children}
      </Link>
    );
  return (
    <Link
      href={href}
      ref={ref as React.Ref<HTMLAnchorElement>}
      rel="noopener noreferrer"
      target="_blank"
    >
      {children}
    </Link>
  );
};

export const EmptyStateAdapter = ({ props, slots }: AdapterProps) => (
  <Box>
    <EmptyState
      description={text(props.description)}
      icon={hostIconComponent(props.icon as HostIcon | undefined)}
      title={text(props.title) ?? ''}
    />
    {slots.action && (
      <Box sx={{ display: 'flex', justifyContent: 'center', mt: -4, pb: 4 }}>
        {slots.action}
      </Box>
    )}
  </Box>
);
