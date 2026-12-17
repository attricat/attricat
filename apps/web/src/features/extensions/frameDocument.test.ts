import { describe, expect, it } from 'vitest';
import { frameDocument } from './frameDocument';

describe('extension frame bootstrap', () => {
  it('permits only its nonce-authorized bootstrap and blob extension module', () => {
    expect(frameDocument).toContain(
      "script-src 'nonce-attricat-bootstrap' blob:",
    );
    expect(frameDocument).toContain('<script nonce="attricat-bootstrap">');
    expect(frameDocument).not.toContain("script-src 'unsafe-inline'");
    expect(frameDocument).toContain("connect-src 'none'");
  });

  it('uses a versioned MessageChannel protocol rather than direct network access', () => {
    expect(frameDocument).toContain("type:'attricat:request.v1'");
    expect(frameDocument).toContain("message?.type !== 'attricat:response.v1'");
    expect(frameDocument).toContain("connect-src 'none'");
  });

  it('mounts the artifact inside the frame and delivers context through its port', () => {
    expect(frameDocument).toContain('attricat:context-update.v1');
    expect(frameDocument).toContain('attricat:context-changed.v1');
    expect(frameDocument).toContain('attricat:shutdown.v1');
    expect(frameDocument).toContain('module.mount(root, globalThis.attricat)');
    expect(frameDocument).not.toContain(
      'document.createElement(event.data.element)',
    );
    expect(frameDocument).not.toContain("window.addEventListener('popstate'");
  });

  it('exposes refresh only through the MessageChannel broker', () => {
    expect(frameDocument).toContain(
      "refresh: detail => call('refresh', detail)",
    );
  });

  it('applies and announces the color mode for every contribution', () => {
    expect(frameDocument).toContain('; applyTheme(event.data.theme); ');
    expect(frameDocument).toContain("colorModes = ['light', 'dark']");
    expect(frameDocument).toContain(
      'document.documentElement.style.colorScheme = theme.color_mode',
    );
    expect(frameDocument).toContain(
      "message?.type === 'attricat:theme-update.v1'",
    );
    expect(frameDocument).toContain('attricat:theme-changed.v1');
  });

  it('applies and announces the viewer locale for every contribution', () => {
    expect(frameDocument).toContain('; applyLocale(event.data.locale); try {');
    expect(frameDocument).toContain(
      "localeMembers = ['language', 'format_locale', 'time_zone']",
    );
    expect(frameDocument).toContain(
      'document.documentElement.lang = locale.language',
    );
    expect(frameDocument).toContain(
      "message?.type === 'attricat:locale-update.v1'",
    );
    expect(frameDocument).toContain('attricat:locale-changed.v1');
  });

  it('tells every contribution the web URL of its deployment', () => {
    expect(frameDocument).toContain(
      'deployment: {web_url: event.data.deployment?.web_url ?? null}',
    );
  });

  it('exposes storage only through the MessageChannel broker', () => {
    expect(frameDocument).toContain(
      "storage: { get: detail => call('storage.get'",
    );
    expect(frameDocument).toContain("call('storage.set'");
    expect(frameDocument).toContain("call('storage.delete'");
    expect(frameDocument).toContain("call('storage.list'");
  });

  it('reports an uncaught error that leaves the mounted frame empty', () => {
    expect(frameDocument).toContain("window.addEventListener('error'");
    expect(frameDocument).toContain(
      'root.getBoundingClientRect().height === 0',
    );
    expect(frameDocument).not.toContain(
      "addEventListener('unhandledrejection'",
    );
  });
});
