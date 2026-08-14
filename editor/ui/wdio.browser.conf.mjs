import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';

const repo = resolve(process.cwd(), '../..');
const project = resolve(repo, 'target/AuraliaE2E044Run2');
const sessionFile = resolve(project, '.auralia/session/automation.json');
const screenshots = resolve(repo, 'target/editor-e2e/screenshots');

async function waitForSession() {
  for (let attempt = 0; attempt < 120; attempt += 1) {
    if (existsSync(sessionFile)) {
      const session = JSON.parse(readFileSync(sessionFile, 'utf8'));
      if (session.pid && session.url) return session;
    }
    await new Promise((resolvePromise) => setTimeout(resolvePromise, 250));
  }
  throw new Error(`Auralia automation session did not appear: ${sessionFile}`);
}

export const config = {
  runner: 'local',
  specs: ['./e2e/**/*.e2e.mjs'],
  maxInstances: 1,
  logLevel: 'warn',
  bail: 0,
  waitforTimeout: 15000,
  connectionRetryTimeout: 120000,
  connectionRetryCount: 2,
  framework: 'mocha',
  reporters: ['spec'],
  mochaOpts: { ui: 'bdd', timeout: 180000 },
  capabilities: [{
    browserName: 'chrome',
    'goog:chromeOptions': {
      binary: 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
      args: ['--headless=new', '--disable-gpu', '--force-device-scale-factor=1', '--window-size=1600,1000']
    }
  }],
  onPrepare: async () => {
    mkdirSync(screenshots, { recursive: true });
    rmSync(sessionFile, { force: true });
    const child = spawn(
      'cargo',
      ['run', '--quiet', '--bin', 'AuraliaEditor', '--', project, '--automation', '--no-audio'],
      { cwd: repo, windowsHide: true, detached: true, stdio: 'ignore' }
    );
    child.unref();
    await waitForSession();
  },
  onComplete: async () => {
    if (!existsSync(sessionFile)) return;
    const session = JSON.parse(readFileSync(sessionFile, 'utf8'));
    try { process.kill(session.pid); } catch { /* already stopped */ }
    rmSync(sessionFile, { force: true });
  }
};
