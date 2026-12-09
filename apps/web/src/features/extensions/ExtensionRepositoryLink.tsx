import { Link, type LinkProps } from '@mui/material';
import { NewTabIcon } from '../../components/NewTabIcon';
import { githubRepositoryUrl } from './extensionPageUtils';

/**
 * Opens an extension's GitHub repository in a new tab, named by its address
 * without the scheme, such as `github.com/acme/widget`.
 */
export const ExtensionRepositoryLink = ({
  repository,
  variant = 'body2',
}: {
  /** The extension's `github:owner/repository`. */
  repository: string;
  variant?: LinkProps['variant'];
}) => {
  const url = githubRepositoryUrl(repository);
  const { host, pathname } = new URL(url);
  return (
    <Link
      href={url}
      rel="noopener noreferrer"
      sx={{ alignItems: 'center', display: 'inline-flex', gap: 0.5 }}
      target="_blank"
      variant={variant}
    >
      {host + pathname}
      <NewTabIcon />
    </Link>
  );
};
