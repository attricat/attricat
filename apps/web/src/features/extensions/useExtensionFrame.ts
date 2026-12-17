import { useTheme } from '@mui/material';
import { useQueryClient } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { useEffect, useRef, useState } from 'react';
import { hostBrokerDependencies } from './hostBrokerDependencies';
import {
  getExtensionArtifact,
  reportExtensionFrameFailure,
  type ExtensionContribution,
} from './api';
import {
  defaultExtensionFrameHeight,
  extensionMessageTypes,
  extensionStartTimeout,
  type FrameFailureKind,
  frameFailureKinds,
  renderingModes,
  maximumExtensionFrameHeight,
} from './constants';
import { postBrokerResponse } from './extensionBroker';
import {
  brokerRequest,
  extensionRunStates,
  recordRun,
} from './diagnostics/extensionDiagnosticsStore';
import { useExtensionDeployment } from './extensionDeployment';
import { useExtensionLocale } from './extensionLocale';
import { contributionKey } from './outletContributions';

type FrameContext = Record<string, unknown>;

/** Translation keys for the host-rendered frame failure states. */
type FrameErrorKey =
  | 'extensions.contentLoadFailed'
  | 'extensions.startFailed'
  | 'extensions.startTimedOut'
  | 'extensions.stoppedWorking';

/** The failures reported to the server, by the key the frame shows. */
const reportedFailures: Partial<Record<FrameErrorKey, FrameFailureKind>> = {
  'extensions.startFailed': frameFailureKinds.startFailed,
  'extensions.stoppedWorking': frameFailureKinds.stoppedWorking,
};

type UseExtensionFrameOptions = {
  contribution: ExtensionContribution;
  context: FrameContext;
  onContentHeight?: (height: number) => void;
  onFailure?: () => void;
  onReady?: () => void;
};

const clampFrameHeight = (height: number) =>
  Math.min(Math.max(0, height), maximumExtensionFrameHeight);

/**
 * Owns one extension frame session: it waits for the frame document to load,
 * sends the artifact over a fresh MessageChannel, and brokers frame requests.
 */
export const useExtensionFrame = ({
  contribution,
  context,
  onContentHeight,
  onFailure,
  onReady,
}: UseExtensionFrameOptions) => {
  const iframeRef = useRef<HTMLIFrameElement>(null);
  const portRef = useRef<MessagePort | undefined>(undefined);
  const contextKey = JSON.stringify(context);
  const contextRef = useRef(contextKey);
  // Callbacks are read through refs so a parent re-render with new inline
  // callbacks never restarts the frame or calls a stale callback.
  const callbacksRef = useRef({ onContentHeight, onFailure, onReady });
  useEffect(() => {
    callbacksRef.current = { onContentHeight, onFailure, onReady };
  }, [onContentHeight, onFailure, onReady]);
  useEffect(() => {
    contextRef.current = contextKey;
  }, [contextKey]);
  // The color mode is delivered through the port, so switching it never
  // restarts a frame. Every contribution receives it.
  const colorMode = useTheme().palette.mode;
  const colorModeRef = useRef(colorMode);
  useEffect(() => {
    colorModeRef.current = colorMode;
  }, [colorMode]);
  // The viewer's language, number format and time zone travel the same way.
  const locale = useExtensionLocale();
  const localeRef = useRef(locale);
  useEffect(() => {
    localeRef.current = locale;
  }, [locale]);
  // Fixed for the page's lifetime: the app loads it before it renders.
  const deployment = useExtensionDeployment();
  const deploymentRef = useRef(deployment);
  useEffect(() => {
    deploymentRef.current = deployment;
  }, [deployment]);
  // Another page's frame must load even though this one failed.
  const [failure, setFailure] = useState<{
    errorKey: FrameErrorKey;
    frameKey: string;
  }>();
  const [ready, setReady] = useState(false);
  const [height, setHeight] = useState(defaultExtensionFrameHeight);
  // The frame reports readiness just before its first size, so `ready` alone
  // still carries the default height.
  const [measured, setMeasured] = useState(false);
  const [loadedFrame, setLoadedFrame] = useState<string>();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  // Context changes are delivered through the broker. A contribution keeps its
  // frame and subscriptions until it is unmounted or anything sent with init
  // changes: its release, configuration or capabilities. The frame document
  // mounts once, so those changes load a new frame instead of a second init.
  const frameKey = `${contributionKey(contribution)}:${JSON.stringify([
    contribution.configuration,
    contribution.capabilities,
  ])}`;
  const contributionRef = useRef(contribution);
  useEffect(() => {
    contributionRef.current = contribution;
  }, [contribution]);

  useEffect(() => {
    if (loadedFrame !== frameKey) return;
    const contribution = contributionRef.current;
    const readContext = () => JSON.parse(contextRef.current) as FrameContext;
    const frameContext = readContext();
    let disposed = false;
    let port: MessagePort | undefined;
    // The Inspector lists each frame with how long it took to start.
    const runKey = contributionKey(contribution);
    const identity = {
      extensionId: contribution.extension_id,
      extensionName: contribution.extension_name,
      contributionId: contribution.id,
      rendering: renderingModes.frame,
    };
    const startedAt = performance.now();
    recordRun(runKey, { ...identity, state: extensionRunStates.starting });
    let reported = false;
    const fail = (key: FrameErrorKey) => {
      const kind = reportedFailures[key];
      // Once per frame, without waiting: the frame shows its failure either way.
      if (kind && !reported) {
        reported = true;
        reportExtensionFrameFailure(
          contribution.extension_id,
          contribution.id,
          kind,
        ).catch(() => undefined);
      }
      recordRun(runKey, {
        ...identity,
        state: extensionRunStates.failed,
        errorCode: key,
      });
      callbacksRef.current.onFailure?.();
      setFailure({ errorKey: key, frameKey });
    };
    const timer = window.setTimeout(() => {
      if (!disposed) fail('extensions.startTimedOut');
    }, extensionStartTimeout);
    const start = async () => {
      try {
        const artifact = await getExtensionArtifact(
          contribution.extension_id,
          contribution.id,
        );
        if (disposed || !iframeRef.current?.contentWindow) return;
        const channel = new MessageChannel();
        const hostPort = channel.port1;
        let started = false;
        port = hostPort;
        portRef.current = hostPort;
        hostPort.onmessage = async ({ data }) => {
          if (!data || typeof data !== 'object') return;
          if (data.type === extensionMessageTypes.ready) {
            started = true;
            window.clearTimeout(timer);
            recordRun(runKey, {
              ...identity,
              state: extensionRunStates.ready,
              startMs: performance.now() - startedAt,
            });
            callbacksRef.current.onReady?.();
            setReady(true);
            return;
          }
          if (data.type === extensionMessageTypes.error) {
            // After it started, the frame reports an error that left it empty.
            fail(
              started ? 'extensions.stoppedWorking' : 'extensions.startFailed',
            );
            return;
          }
          if (
            data.type === extensionMessageTypes.resize &&
            typeof data.height === 'number' &&
            Number.isFinite(data.height)
          ) {
            const nextHeight = clampFrameHeight(data.height);
            setHeight(nextHeight);
            setMeasured(true);
            callbacksRef.current.onContentHeight?.(nextHeight);
            return;
          }
          if (
            data.type !== extensionMessageTypes.request ||
            typeof data.id !== 'string'
          )
            return;
          try {
            const result = await brokerRequest(
              { method: data.method, payload: data.payload },
              {
                ...hostBrokerDependencies({
                  contribution,
                  initialContext: frameContext,
                  navigate,
                  queryClient,
                }),
                currentContext: readContext,
              },
            );
            postBrokerResponse(hostPort, data.id, { ok: true, data: result });
          } catch {
            postBrokerResponse(hostPort, data.id, { ok: false });
          }
        };
        iframeRef.current.contentWindow.postMessage(
          {
            type: extensionMessageTypes.init,
            artifact,
            configuration: contribution.configuration,
            capabilities: contribution.capabilities,
            context: frameContext,
            theme: { color_mode: colorModeRef.current },
            locale: localeRef.current,
            deployment: deploymentRef.current,
          },
          '*',
          [channel.port2],
        );
      } catch {
        if (!disposed) fail('extensions.contentLoadFailed');
      }
    };
    void start();
    return () => {
      disposed = true;
      window.clearTimeout(timer);
      port?.postMessage({ type: extensionMessageTypes.shutdown });
      port?.close();
      if (portRef.current === port) portRef.current = undefined;
    };
  }, [frameKey, loadedFrame, navigate, queryClient]);

  useEffect(() => {
    if (!ready) return;
    // Only the parent-owned port can update context; the opaque frame cannot
    // forge this versioned message or choose another contribution context.
    portRef.current?.postMessage({
      type: extensionMessageTypes.contextUpdate,
      context: JSON.parse(contextKey) as FrameContext,
    });
  }, [contextKey, ready]);

  useEffect(() => {
    if (!ready) return;
    portRef.current?.postMessage({
      type: extensionMessageTypes.themeUpdate,
      theme: { color_mode: colorMode },
    });
  }, [colorMode, ready]);

  useEffect(() => {
    if (!ready) return;
    portRef.current?.postMessage({
      type: extensionMessageTypes.localeUpdate,
      locale,
    });
  }, [locale, ready]);

  const handleFrameLoad = () => {
    setFailure(undefined);
    setHeight(defaultExtensionFrameHeight);
    setMeasured(false);
    setReady(false);
    setLoadedFrame(frameKey);
  };

  return {
    errorKey: failure?.frameKey === frameKey ? failure.errorKey : undefined,
    frameKey,
    handleFrameLoad,
    height,
    iframeRef,
    measured,
    ready,
  };
};
