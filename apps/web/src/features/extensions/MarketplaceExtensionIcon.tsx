import { Box, Skeleton } from '@mui/material';
import { useState } from 'react';
import { ExtensionIcon } from '../../components/systemIcons';
import { repositoryParts } from './extensionPageUtils';
import { registryIconUrl } from './managementApi';

/** The square a marketplace entry's icon fills. */
const marketplaceIconSize = 40;

const iconLoadStates = {
  loading: 'loading',
  loaded: 'loaded',
  failed: 'failed',
} as const;
type IconLoadState = (typeof iconLoadStates)[keyof typeof iconLoadStates];

/**
 * The icon a registry names for an extension, with a placeholder while it
 * loads. An extension without one, such as a side-loaded one, or whose icon
 * cannot load, shows the generic extension icon. Decorative: the extension's
 * name is always beside it.
 */
export const MarketplaceExtensionIcon = ({
  hasIcon,
  repository,
}: {
  hasIcon: boolean;
  /** The entry's `github:owner/repository`. */
  repository: string;
}) => {
  const [state, setState] = useState<IconLoadState>(iconLoadStates.loading);
  const [owner = '', name = ''] = repositoryParts(repository);
  const size = marketplaceIconSize;
  if (!hasIcon || state === iconLoadStates.failed)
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
        <ExtensionIcon />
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
        src={registryIconUrl(owner, name)}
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
