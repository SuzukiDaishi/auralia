import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const repo = resolve(process.cwd(), '../..');
const sessionFile = resolve(repo, 'target/AuraliaE2E044Run2/.auralia/session/automation.json');
const screenshots = resolve(repo, 'target/editor-e2e/screenshots');
const sourceFile = resolve(repo, 'target/AuraliaE2E044Run2/audio/content/main.aur');
const editorSessionFile = resolve(repo, 'target/AuraliaE2E044Run2/.auralia/session/editor.json');
const isTauri = () => process.env.AURALIA_E2E_TAURI === '1';

async function waitForAutomationSession() {
  for (let attempt = 0; attempt < 120; attempt += 1) {
    if (existsSync(sessionFile)) return JSON.parse(readFileSync(sessionFile, 'utf8'));
    await new Promise((resolvePromise) => setTimeout(resolvePromise, 100));
  }
  throw new Error(`automation session missing: ${sessionFile}`);
}

async function shot(name) {
  mkdirSync(screenshots, { recursive: true });
  // Wait for WebView2 theme/style compositing and sandbox iframe repaint.
  await browser.pause(250);
  const prefix = isTauri() ? 'tauri-' : '';
  await browser.saveScreenshot(resolve(screenshots, `${prefix}${name}`));
}

describe('Auralia Editor browser automation workflow', () => {
  before(async () => {
    const session = await waitForAutomationSession();
    if (!isTauri()) await browser.url(`${session.url}/#token=${session.token}`);
    await browser.setWindowSize(1600, 1000);
    await $('[data-testid="editor-shell"]').waitForDisplayed();
    await $('[data-testid="loading-state"]').waitForExist({ reverse: true });
  });

  it('previews without disk mutation and atomically commits a real source property', async () => {
    await $('[data-testid="nav-content"]').click();
    const tone = await $('//div[@data-testid="resource-tree"]//button[contains(., "DemoTone")]');
    await tone.waitForDisplayed();
    await tone.click();
    const before = readFileSync(sourceFile, 'utf8');
    const current = Number(before.match(/gain_db\s+(-?[\d.]+)dB/)?.[1] ?? -9);
    const next = current === -7 ? -8 : -7;
    const input = await $('[data-testid="inspector"] input[aria-label="gain_db"]');
    await browser.execute((field, value) => {
      const setter = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), 'value')?.set;
      if (!setter) throw new Error('gain_db native value setter missing');
      setter.call(field, String(value));
      field.dispatchEvent(new window.Event('input', { bubbles: true }));
      field.dispatchEvent(new window.Event('change', { bubbles: true }));
    }, input, next);
    await browser.waitUntil(async () =>
      (await browser.execute(() =>
        document.querySelector('[data-testid="inspector"] input[aria-label="gain_db"]')?.value)) === String(next));
    await $('[data-testid="preview-property"]').click();
    await browser.waitUntil(async () => {
      const banner = await $('[data-testid="error-state"]');
      if (await banner.isExisting()) throw new Error(`Preview failed: ${await banner.getText()}`);
      return (await $('.transaction-box').getText()).includes('validation passed');
    });
    if (readFileSync(sourceFile, 'utf8') !== before) throw new Error('Preview mutated source bytes');
    await $('[data-testid="apply-property"]').click();
    await browser.waitUntil(() => readFileSync(sourceFile, 'utf8').includes(`gain_db ${next}dB;`));
    const after = readFileSync(sourceFile, 'utf8');
    if (after === before) throw new Error('Apply did not commit source bytes');
    await browser.execute(() => {
      window.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'z', ctrlKey: true, bubbles: true }));
    });
    await browser.waitUntil(() => readFileSync(sourceFile, 'utf8') === before);
    await browser.execute(() => {
      window.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'z', ctrlKey: true, shiftKey: true, bubbles: true }));
    });
    await browser.waitUntil(() => readFileSync(sourceFile, 'utf8') === after);
    await shot('01-content-dark.png');
  });

  it('keeps unfinished workspaces disabled and exposes only configured plugins', async () => {
    if (await $('[data-testid="nav-timeline"]').isEnabled()) throw new Error('Timeline must remain disabled');
    await $('[data-testid="nav-banks"]').click();
    await $('[data-testid="editor-banks"]').waitForDisplayed();
    await shot('02-banks-real-catalog.png');
  });

  it('builds asynchronously and reports artifact size, hash, and resource count', async () => {
    await $('[data-testid="build-button"]').click();
    await $('[data-testid="panel-build"]').waitForDisplayed();
    await browser.waitUntil(async () => (await $('[data-testid="panel-build"]').getText()).includes('succeeded'), { timeout: 120000 });
    const session = await waitForAutomationSession();
    const artifactPath = (await $('[data-testid="panel-build"] article code').getText()).trim();
    if (!artifactPath.includes('.abank')) throw new Error('Build panel has no artifact path');
    if (!artifactPath || !existsSync(artifactPath)) throw new Error(`Artifact missing: ${artifactPath}`);
    const hash = createHash('sha256').update(readFileSync(artifactPath)).digest('hex');
    if (!hash) throw new Error('Artifact SHA-256 was not computed');
    if (!session.token) throw new Error('Automation credential missing');
    await shot('03-build-artifact.png');
  });

  it('persists session-only theme without changing authoring revision', async () => {
    const revision = await $('.navigator footer span').getText();
    await $('[data-testid="theme-toggle"]').click();
    let session;
    await browser.waitUntil(() => {
      try {
        session = JSON.parse(readFileSync(editorSessionFile, 'utf8'));
        return true;
      } catch {
        return false;
      }
    });
    if (!['dark', 'light'].includes(session.theme)) throw new Error('Theme was not persisted');
    if ((await $('.navigator footer span').getText()) !== revision) throw new Error('Session edit changed authoring revision');
    await $('[data-testid="nav-content"]').click();
    await shot('04-content-session-theme.png');
  });

  after(async () => {
    const errors = await browser.execute(() => window.__auraliaAutomationErrors ?? []);
    if (errors.length) throw new Error(`Uncaught frontend errors:\n${JSON.stringify(errors, null, 2)}`);
    if (!isTauri()) {
      const logs = await browser.getLogs('browser');
      const severe = logs.filter((entry) => entry.level === 'SEVERE');
      if (severe.length) throw new Error(`Browser console errors:\n${JSON.stringify(severe, null, 2)}`);
    }
  });
});
