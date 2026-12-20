import { Box, Skeleton } from '@mui/material';
import type { LucideIcon } from 'lucide-react';
import { useState } from 'react';

/** The square a registry entry's icon fills. */
const registryIconSize = 40;

const iconLoadStates = {
  loading: 'loading',
  loaded: 'loaded',
  failed: 'failed',
} as const;
type IconLoadState = (typeof iconLoadStates)[keyof typeof iconLoadStates];

/**
 * The icon a registry names for an entry, with a placeholder while it loads.
 * Without one (`src` is `null`), or when it cannot load, `fallback` stands in.
 * Decorative: the entry's name is always beside it.
 */
export const RegistryIcon = ({
  fallback: Fallback,
  src,
}: {
  fallback: LucideIcon;
  src: string | null;
}) => {
  const [state, setState] = useState<IconLoadState>(iconLoadStates.loading);
  const size = registryIconSize;
  if (src === null || state === iconLoadStates.failed)
    return (
      <Box
        aria-hidden
        sx={{
          alignItems: 'center',
          bgcolor: 'action.hover',
          borderRadius: 1,
          color: 'text.secondary',
          display: 'flex',
          flexShrink: 0,
          height: size,
          justifyContent: 'center',
          width: size,
        }}
      >
        <Fallback />
      </Box>
    );
  return (
    <Box
      sx={{ flexShrink: 0, height: size, position: 'relative', width: size }}
    >
      {state === iconLoadStates.loading && (
        <Skeleton
          height={size}
          sx={{ position: 'absolute' }}
          variant="rounded"
          width={size}
        />
      )}
      <Box
        alt=""
        component="img"
        height={size}
        onError={() => setState(iconLoadStates.failed)}
        onLoad={() => setState(iconLoadStates.loaded)}
        src={src}
        sx={{
          display: 'block',
          objectFit: 'contain',
          visibility: state === iconLoadStates.loaded ? 'visible' : 'hidden',
        }}
        width={size}
      />
    </Box>
  );
};
