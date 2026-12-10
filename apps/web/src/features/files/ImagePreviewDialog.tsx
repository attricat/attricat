import {
  Alert,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Stack,
  Typography,
} from '@mui/material';
import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import {
  ChevronLeftIcon,
  ChevronRightIcon,
  DownloadIcon,
  ShrinkIcon,
  ZoomInIcon,
  ZoomOutIcon,
} from 'lucide-react';
import { fileDownloadUrl } from './api';
import {
  DISPLAY_VARIANT_KIND,
  IMAGE_MAX_ZOOM,
  IMAGE_MIN_ZOOM,
  IMAGE_ZOOM_STEP,
} from './constants';
import type { GalleryFile } from './ImageGallery';
import { useFileVariant } from './useFileVariant';
import { ActionsMenu } from '../../components/ActionsMenu';
import { CloseIconButton } from '../../components/CloseIconButton';
import { LoadingSpinner } from '../../components/LoadingState';

const ImagePreview = ({
  actions,
  file,
}: {
  /** Shown at the end of the zoom controls, such as a menu of actions. */
  actions?: ReactNode;
  file: GalleryFile;
}) => {
  const { t } = useTranslation();
  const [zoom, setZoom] = useState(IMAGE_MIN_ZOOM);
  const [failed, setFailed] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const viewport = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const {
    metadata,
    ready,
    unavailable: variantUnavailable,
    variant,
  } = useFileVariant(file.id, DISPLAY_VARIANT_KIND);
  const unavailable = variantUnavailable || failed;
  useEffect(() => {
    const element = viewport.current;
    if (!element) return;
    const measure = () =>
      setSize({ width: element.clientWidth, height: element.clientHeight });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  const width = variant?.width ?? size.width;
  const height = variant?.height ?? size.height;
  const fit =
    width && height ? Math.min(size.width / width, size.height / height, 1) : 1;
  const changeZoom = (next: number) => {
    setZoom(Math.max(IMAGE_MIN_ZOOM, Math.min(IMAGE_MAX_ZOOM, next)));
    viewport.current?.scrollTo?.({ left: 0, top: 0 });
  };
  return (
    <Stack spacing={2}>
      <Stack
        direction="row"
        sx={{ alignItems: 'center', flexWrap: 'wrap', gap: 1 }}
      >
        <Button
          disabled={!loaded || unavailable || zoom <= IMAGE_MIN_ZOOM}
          onClick={() => changeZoom(zoom - IMAGE_ZOOM_STEP)}
          startIcon={<ZoomOutIcon />}
        >
          {t('files.zoomOut')}
        </Button>
        <Button
          disabled={!loaded || unavailable || zoom >= IMAGE_MAX_ZOOM}
          onClick={() => changeZoom(zoom + IMAGE_ZOOM_STEP)}
          startIcon={<ZoomInIcon />}
        >
          {t('files.zoomIn')}
        </Button>
        <Button
          disabled={!loaded || unavailable}
          onClick={() => changeZoom(IMAGE_MIN_ZOOM)}
          startIcon={<ShrinkIcon />}
        >
          {t('files.fitImage')}
        </Button>
        <Typography aria-live="polite">
          {t('files.zoomLevel', { percent: zoom * 100 })}
        </Typography>
        {actions && <Box sx={{ ml: 'auto' }}>{actions}</Box>}
      </Stack>
      <Box
        ref={viewport}
        role="region"
        aria-label={t('files.imageViewport')}
        tabIndex={0}
        sx={{ height: '60vh', overflow: 'auto', bgcolor: 'background.default' }}
      >
        {unavailable ? (
          <Alert severity="warning">{t('files.imageUnavailable')}</Alert>
        ) : (
          <>
            {!loaded && <LoadingSpinner label={t('files.imageLoading')} />}
            {ready && variant && (
              <Box
                component="img"
                alt={file.filename}
                src={fileDownloadUrl(file.id, DISPLAY_VARIANT_KIND)}
                onLoad={() => setLoaded(true)}
                onError={() => setFailed(true)}
                sx={{
                  display: 'block',
                  mx: 'auto',
                  width: width * fit * zoom,
                  height: height * fit * zoom,
                  maxWidth: 'none',
                  visibility: loaded ? 'visible' : 'hidden',
                }}
              />
            )}
          </>
        )}
      </Box>
      {ready && !metadata.isError && (
        <Button
          component="a"
          href={fileDownloadUrl(file.id)}
          startIcon={<DownloadIcon />}
        >
          {t('files.downloadFile', { filename: file.filename })}
        </Button>
      )}
    </Stack>
  );
};

export const ImagePreviewDialog = ({
  files,
  selectedId,
  onSelect,
  onClose,
  renderActions,
}: {
  files: readonly GalleryFile[];
  selectedId: string | null;
  onSelect: (id: string) => void;
  onClose: () => void;
  /**
   * Menu items for the image shown, such as removing it; `closeMenu` closes
   * their menu.
   */
  renderActions?: (file: GalleryFile, closeMenu: () => void) => ReactNode;
}) => {
  const { t } = useTranslation();
  const [menuAnchor, setMenuAnchor] = useState<HTMLElement | null>(null);
  const closeMenu = () => setMenuAnchor(null);
  const titleId = useId();
  const title = useRef<HTMLHeadingElement>(null);
  const select = (id: string) => {
    // A navigation button may become disabled at the end of the gallery.
    // Keep keyboard focus inside the dialog (including Escape handling).
    title.current?.focus();
    onSelect(id);
  };
  const index = files.findIndex((file) => file.id === selectedId);
  const file = files[index];
  return (
    <Dialog
      open={Boolean(file)}
      onClose={onClose}
      fullWidth
      maxWidth="lg"
      aria-labelledby={titleId}
    >
      {file && (
        <>
          <Stack direction="row" sx={{ alignItems: 'center', gap: 1, pr: 2 }}>
            <DialogTitle
              id={titleId}
              ref={title}
              sx={{ flex: 1, minWidth: 0, overflowWrap: 'anywhere' }}
              tabIndex={-1}
            >
              {file.filename}
            </DialogTitle>
            <CloseIconButton
              label={t('files.closePreview')}
              onClick={onClose}
            />
          </Stack>
          <DialogContent>
            <ImagePreview
              actions={
                renderActions && (
                  <ActionsMenu
                    anchor={menuAnchor}
                    label={t('common.actions')}
                    onClose={closeMenu}
                    onOpen={(event) => setMenuAnchor(event.currentTarget)}
                  >
                    {renderActions(file, closeMenu)}
                  </ActionsMenu>
                )
              }
              file={file}
              key={file.id}
            />
          </DialogContent>
          <DialogActions sx={{ flexWrap: 'wrap', justifyContent: 'center' }}>
            <Button
              disabled={index === 0}
              onClick={() => select(files[index - 1].id)}
              startIcon={<ChevronLeftIcon />}
            >
              {t('files.previousImage')}
            </Button>
            <Typography aria-live="polite">
              {t('files.imagePosition', {
                position: index + 1,
                count: files.length,
              })}
            </Typography>
            <Button
              disabled={index === files.length - 1}
              endIcon={<ChevronRightIcon />}
              onClick={() => select(files[index + 1].id)}
            >
              {t('files.nextImage')}
            </Button>
          </DialogActions>
        </>
      )}
    </Dialog>
  );
};
