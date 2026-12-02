import { TableCell } from '@mui/material';
import { RouterLink } from '../../components/RouterLink';

/** A table cell naming an extension, leading to its page. */
export const ExtensionIdCell = ({ extensionId }: { extensionId: string }) => (
  <TableCell>
    <RouterLink params={{ extensionId }} to="/manage/extensions/$extensionId">
      {extensionId}
    </RouterLink>
  </TableCell>
);
