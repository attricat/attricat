import {
  Button,
  Table,
  TableBody,
  TableCell,
  TableContainer,
  TableHead,
  TableRow,
  Typography,
} from '@mui/material';
import { PlusIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { ActionsHeaderCell } from '../../../components/ActionsHeaderCell';
import { compactIconSize } from '../../../components/iconSizes';
import type { Attribute } from '../../records/api';
import { attributeLabel } from '../../records/recordDisplay';

/**
 * The table of records linking to the page's record: a column per attribute
 * and one of row actions, saying so when there are no rows.
 */
export const IncomingRowsTable = ({
  children,
  columns,
  empty,
  label,
}: {
  children: ReactNode;
  columns: readonly Attribute[];
  empty: boolean;
  label: string;
}) => {
  const { t } = useTranslation();
  return (
    <TableContainer sx={{ border: 1, borderColor: 'divider', borderRadius: 1 }}>
      <Table aria-label={label} size="small">
        <TableHead>
          <TableRow>
            {columns.map((attribute) => (
              <TableCell key={attribute.code}>
                {attributeLabel(attribute)}
              </TableCell>
            ))}
            <ActionsHeaderCell />
          </TableRow>
        </TableHead>
        <TableBody>
          {children}
          {empty && (
            <TableRow>
              <TableCell colSpan={columns.length + 1}>
                <Typography color="textSecondary" variant="body2">
                  {t('views.incomingTable.empty')}
                </Typography>
              </TableCell>
            </TableRow>
          )}
        </TableBody>
      </Table>
    </TableContainer>
  );
};

/** Starts a new row; it sits below the rows, where the new one appears. */
export const AddIncomingRowButton = ({
  disabled,
  name,
  onClick,
}: {
  disabled?: boolean;
  /** The linking records' blueprint name. */
  name: string;
  onClick: () => void;
}) => {
  const { t } = useTranslation();
  return (
    <Button
      disabled={disabled}
      onClick={onClick}
      size="small"
      startIcon={<PlusIcon size={compactIconSize} />}
      sx={{ mt: 1 }}
      variant="outlined"
    >
      {t('views.incomingTable.add', { name })}
    </Button>
  );
};
