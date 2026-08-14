import { existsSync, mkdirSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';

process.env.AURALIA_E2E_TAURI = '1';

const repo = resolve(process.cwd(), '../..');
const project = resolve(repo, 'target/AuraliaE2E044Run2');
const application = resolve(repo, 'editor/src-tauri/target/debug/AuraliaEditor.exe');
const screenshots = resolve(repo, 'target/editor-e2e/screenshots');
const sessionFile = resolve(project, '.auralia/session/automation.json');

process.env.AURALIA_PROJECT = project;
process.env.AURALIA_AUTOMATION = '1';
process.env.AURALIA_NO_AUDIO = '1';
if (!process.env.WDIO_WORKER_ID) rmSync(sessionFile, { force: true });

if (!existsSync(application)) {
  throw new Error(`Build the Tauri debug application first: ${application}`);
}

export const config = {
  runner: 'local',
  specs: ['./e2e/**/*.e2e.mjs'],
  maxInstances: 1,
  logLevel: 'warn',
  bail: 0,
  waitforTimeout: 20000,
  connectionRetryTimeout: 120000,
  connectionRetryCount: 1,
  framework: 'mocha',
  reporters: ['spec'],
  mochaOpts: { ui: 'bdd', timeout: 180000 },
  services: [
    [
      '@wdio/tauri-service',
      {
        appBinaryPath: application,
        appArgs: [project, '--automation', '--no-audio'],
        env: {
          AURALIA_PROJECT: project,
          AURALIA_AUTOMATION: '1',
          AURALIA_NO_AUDIO: '1'
        },
        driverProvider: 'embedded',
        embeddedPort: 4445,
        startTimeout: 90000,
        statusPollTimeout: 10000,
        logLevel: 'warn',
        captureFrontendLogs: true,
        frontendLogLevel: 'warn'
      }
    ]
  ],
  capabilities: [
    {
      browserName: 'tauri',
      'tauri:options': {
        application,
        args: [project, '--automation', '--no-audio']
      }
    }
  ],
  onPrepare: () => mkdirSync(screenshots, { recursive: true }),
  onComplete: () => rmSync(sessionFile, { force: true })
};
