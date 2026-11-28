import {
  extensionBrokerMethods,
  extensionCapabilities,
  extensionMessageTypes as message,
  extensionProtocolErrors,
  extensionStorageMethodPrefix,
} from './constants';

const bootstrapNonce = 'attricat-bootstrap';
const method = extensionBrokerMethods;
const storage = (operation: string) =>
  `${extensionStorageMethodPrefix}${operation}`;
// Protocol error texts are fixed host constants without quotes or backslashes.
const errorLiteral = (text: string) => `'${text}'`;

/**
 * The opaque-origin document every extension frame loads. Its nonce-bound
 * bootstrap imports the artifact from a blob URL and talks to the host only
 * through the MessagePort delivered with the versioned init message. An
 * uncaught error that leaves the mounted frame empty, such as a UI library
 * dropping its tree after a render error, is reported as an error too, so the
 * host can say so instead of showing a blank space.
 */
export const frameDocument = `<!doctype html><meta charset="utf-8"><style>html,body{margin:0}</style><meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-${bootstrapNonce}' blob:; connect-src 'none'; img-src data:; style-src 'unsafe-inline'"><body><div id="root"></div><script nonce="${bootstrapNonce}">
(() => { let port; let next = 0; const pending = new Map();
const call = (method, payload) => new Promise((resolve, reject) => { const id = String(++next); pending.set(id, {resolve,reject}); port.postMessage({type:'${message.request}',id,method,payload}); }); const rejectPending = () => { for (const item of pending.values()) item.reject(new Error(${errorLiteral(extensionProtocolErrors.hostRequestCancelled)})); pending.clear(); };
window.addEventListener('message', async (event) => { if (event.source !== parent || event.data?.type !== '${message.init}' || !event.ports[0]) return; port = event.ports[0]; const capabilities = event.data.capabilities; const reportBlank = error => setTimeout(() => { if (root && root.getBoundingClientRect().height === 0) port.postMessage({type:'${message.error}', error: String(error?.message || error)}); }); window.addEventListener('error', event => reportBlank(event.error ?? event.message)); port.onmessage = event => { const message = event.data; if (message?.type === '${message.shutdown}') { rejectPending(); Promise.resolve(cleanup?.()).finally(() => port.close()); return; } if (message?.type === '${message.contextUpdate}') { if (!message.context || typeof message.context !== 'object' || Array.isArray(message.context)) return; globalThis.attricat.context = message.context; capabilities.includes('${extensionCapabilities.events}') && root?.dispatchEvent(new CustomEvent('${message.contextChanged}', {detail: message.context})); return; } if (message?.type === '${message.themeUpdate}') { if (globalThis.attricat.theme && message.theme?.color_mode !== globalThis.attricat.theme.color_mode && applyTheme(message.theme) && root) announceTheme(); return; } if (message?.type !== '${message.response}') return; const item = pending.get(message.id); if (!item) return; pending.delete(message.id); message.ok ? item.resolve(message.data) : item.reject(new Error(message.error || ${errorLiteral(extensionProtocolErrors.hostRequestFailed)})); }; let cleanup; let root; const colorModes = ['light', 'dark']; const applyTheme = theme => { if (!colorModes.includes(theme?.color_mode)) return false; globalThis.attricat.theme = {color_mode: theme.color_mode}; document.documentElement.style.colorScheme = theme.color_mode; return true; }; const announceTheme = () => root.dispatchEvent(new CustomEvent('${message.themeChanged}', {detail: globalThis.attricat.theme})); globalThis.attricat = { request: path => call('${method.attricatRead}', {path}), command: detail => call('${method.command}', detail), refresh: detail => call('${method.refresh}', detail), navigate: detail => call('${method.navigate}', detail), notify: detail => call('${method.notify}', detail), storage: { get: detail => call('${storage('get')}', detail), set: detail => call('${storage('set')}', detail), delete: detail => call('${storage('delete')}', detail), list: detail => call('${storage('list')}', detail) }, dialog: { close: () => call('${method.dialogClose}', {}) }, operations: { start: detail => call('${method.operationsStart}', detail), get: detail => call('${method.operationsGet}', detail), list: () => call('${method.operationsList}', {}), cancel: detail => call('${method.operationsCancel}', detail), download: detail => call('${method.operationsDownload}', detail) }, context: event.data.context, configuration: event.data.configuration }; applyTheme(event.data.theme); try { const url = URL.createObjectURL(new Blob([event.data.artifact], {type:'text/javascript'})); const module = await import(url); URL.revokeObjectURL(url); if (typeof module.mount !== 'function') throw new Error(${errorLiteral(extensionProtocolErrors.missingMountExport)}); root = document.getElementById('root'); cleanup = await module.mount(root, globalThis.attricat); if (typeof cleanup !== 'function') cleanup = undefined; const resize = () => port.postMessage({type:'${message.resize}', height: root.getBoundingClientRect().height}); new ResizeObserver(resize).observe(root); new MutationObserver(resize).observe(root, {childList:true, characterData:true, subtree:true}); if (event.data.capabilities.includes('${extensionCapabilities.events}')) root.dispatchEvent(new CustomEvent('${message.contextChanged}', {detail:event.data.context})); if (globalThis.attricat.theme) announceTheme(); port.postMessage({type:'${message.ready}'}); resize(); } catch (error) { port.postMessage({type:'${message.error}', error: String(error?.message || error)}); } }); })();
</script>`;

/**
 * The opaque-origin document a headless handler frame loads, for a
 * client-side field-notes source. It imports the artifact like a frame does,
 * but calls its `handle(request, attricat)` export for each host request and
 * offers only reads (`attricat.request`) back to the host.
 */
export const handlerFrameDocument = `<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-${bootstrapNonce}' blob:; connect-src 'none'"><body><script nonce="${bootstrapNonce}">
(() => { let port; let next = 0; const pending = new Map();
const call = (method, payload) => new Promise((resolve, reject) => { const id = String(++next); pending.set(id, {resolve,reject}); port.postMessage({type:'${message.request}',id,method,payload}); });
window.addEventListener('message', async (event) => { if (event.source !== parent || event.data?.type !== '${message.init}' || !event.ports[0]) return; port = event.ports[0]; let module; const api = { request: path => call('${method.attricatRead}', {path}) };
port.onmessage = async event => { const message = event.data; if (message?.type === '${message.response}') { const item = pending.get(message.id); if (!item) return; pending.delete(message.id); message.ok ? item.resolve(message.data) : item.reject(new Error(message.error || ${errorLiteral(extensionProtocolErrors.hostRequestFailed)})); return; } if (message?.type !== '${message.handle}' || !module) return; try { const result = await module.handle(message.request, api); port.postMessage({type:'${message.handled}', id: message.id, ok: true, result}); } catch (error) { port.postMessage({type:'${message.handled}', id: message.id, ok: false, error: String(error?.message || error)}); } };
try { const url = URL.createObjectURL(new Blob([event.data.artifact], {type:'text/javascript'})); const imported = await import(url); URL.revokeObjectURL(url); if (typeof imported.handle !== 'function') throw new Error(${errorLiteral(extensionProtocolErrors.missingHandleExport)}); module = imported; port.postMessage({type:'${message.ready}'}); } catch (error) { port.postMessage({type:'${message.error}', error: String(error?.message || error)}); } }); })();
</script>`;
