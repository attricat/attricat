import { nativeMessageTypes } from './constants';
import { nativeSandboxDocument } from './sandboxDocument';

/**
 * Where extension Workers run. It is a host decision: today every Worker
 * starts in one shared sandbox frame, and an extension could later get its
 * own frame without any change to extensions or this host.
 */
export type NativeIsolation = {
  /** Starts a Worker from the artifact, giving it only `port`. */
  start: (
    key: string,
    artifact: string,
    port: MessagePort,
    onError: () => void,
  ) => Promise<void>;
  stop: (key: string) => void;
};

/**
 * The session's hidden sandbox frame. Every extension's Worker starts inside
 * it, never in Attricat's realm, and each Worker gets only its own port.
 */
class NativeSandbox implements NativeIsolation {
  #control: Promise<MessagePort> | undefined;
  #errors = new Map<string, () => void>();

  #frame() {
    this.#control ??= new Promise((resolve) => {
      const frame = document.createElement('iframe');
      frame.setAttribute('sandbox', 'allow-scripts');
      frame.srcdoc = nativeSandboxDocument;
      frame.hidden = true;
      frame.tabIndex = -1;
      frame.title = 'Attricat extensions';
      frame.setAttribute('aria-hidden', 'true');
      frame.addEventListener(
        'load',
        () => {
          const channel = new MessageChannel();
          channel.port1.onmessage = ({ data }) => {
            if (data?.type === nativeMessageTypes.workerError)
              this.#errors.get(String(data.key))?.();
          };
          frame.contentWindow?.postMessage(
            { type: nativeMessageTypes.sandboxInit },
            '*',
            [channel.port2],
          );
          resolve(channel.port1);
        },
        { once: true },
      );
      document.body.append(frame);
    });
    return this.#control;
  }

  async start(
    key: string,
    artifact: string,
    port: MessagePort,
    onError: () => void,
  ) {
    this.#errors.set(key, onError);
    (await this.#frame()).postMessage(
      { type: nativeMessageTypes.start, key, artifact },
      [port],
    );
  }

  stop(key: string) {
    this.#errors.delete(key);
    void this.#control?.then((control) =>
      control.postMessage({ type: nativeMessageTypes.stop, key }),
    );
  }
}

export const sandbox = new NativeSandbox();
