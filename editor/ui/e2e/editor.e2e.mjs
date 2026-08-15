import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, statSync } from "node:fs";
import { resolve } from "node:path";

const repo = resolve(process.cwd(), "../..");
const project = resolve(repo, "target/AuraliaE2E044Run2");
const sessionFile = resolve(project, ".auralia/session/automation.json");
const screenshots = resolve(repo, "target/editor-e2e/screenshots");
const sourceFile = resolve(project, "audio/content/main.aur");
const editorSessionFile = resolve(project, ".auralia/session/editor.json");
const isTauri = () => process.env.AURALIA_E2E_TAURI === "1";

async function waitForAutomationSession() {
  for (let attempt = 0; attempt < 120; attempt += 1) {
    if (existsSync(sessionFile))
      return JSON.parse(readFileSync(sessionFile, "utf8"));
    await new Promise((resolvePromise) => setTimeout(resolvePromise, 100));
  }
  throw new Error(`automation session missing: ${sessionFile}`);
}

async function shot(name) {
  mkdirSync(screenshots, { recursive: true });
  // Wait for WebView2 theme/style compositing and sandbox iframe repaint.
  await browser.pause(250);
  const prefix = isTauri() ? "tauri-" : "";
  await browser.saveScreenshot(resolve(screenshots, `${prefix}${name}`));
}

async function authoringRevision() {
  const text = await $('[data-testid="authoring-revision"]').getText();
  const match = text.match(/Revision\s+(\d+)/);
  if (!match) throw new Error(`Authoring revision is not readable: ${text}`);
  return match[1];
}

async function resourceByName(name) {
  const result = await browser.execute((expectedName) => {
    const rows = [
      ...document.querySelectorAll(
        '[data-testid="resource-tree"] [data-resource-id]',
      ),
    ];
    const row = rows.find(
      (candidate) =>
        candidate
          .querySelector(".resource-name strong")
          ?.textContent?.trim() === expectedName,
    );
    if (!row) return null;
    return {
      id: row.getAttribute("data-resource-id"),
      name: row.querySelector(".resource-name strong")?.textContent?.trim(),
    };
  }, name);
  if (!result?.id || result.name !== name) {
    throw new Error(
      `Indexed resource is missing from the Resource Browser: ${name}`,
    );
  }
  if (!/^[A-Za-z0-9:_-]+$/.test(result.id)) {
    throw new Error(`ResourceId is unsafe for a stable selector: ${result.id}`);
  }
  return {
    id: result.id,
    selector: `[data-testid="resource-tree"] [data-resource-id="${result.id}"]`,
  };
}

async function selectAndVerify(name) {
  const resource = await resourceByName(name);
  await $(resource.selector).click();
  await browser.waitUntil(
    async () => {
      const browserId = await $(resource.selector).getAttribute(
        "data-resource-id",
      );
      const selected = await $(resource.selector).getAttribute("aria-selected");
      const documentId = await $('[data-testid="central-editor"]').getAttribute(
        "data-resource-id",
      );
      const inspectorId = await $('[data-testid="inspector"]').getAttribute(
        "data-resource-id",
      );
      return (
        browserId === resource.id &&
        selected === "true" &&
        documentId === resource.id &&
        inspectorId === resource.id
      );
    },
    {
      timeoutMsg: `${name} did not propagate its ResourceId through Browser, Document, and Inspector`,
    },
  );
  return resource;
}

async function beginTransactionCapture() {
  await browser.execute(() => {
    window.__auraliaE2ETransactions = [];
    window.__auraliaE2EOriginalFetch = window.fetch;
    window.fetch = function captureTransaction(input, init) {
      const url = typeof input === "string" ? input : input.url;
      if (url.endsWith("/v1/transactions") && typeof init?.body === "string") {
        try {
          window.__auraliaE2ETransactions.push(JSON.parse(init.body));
        } catch {
          // The Host will report malformed payloads; the test only records JSON requests.
        }
      }
      return window.__auraliaE2EOriginalFetch.call(window, input, init);
    };
  });
}

async function endTransactionCapture() {
  return browser.execute(() => {
    const transactions = window.__auraliaE2ETransactions ?? [];
    if (window.__auraliaE2EOriginalFetch) {
      window.fetch = window.__auraliaE2EOriginalFetch;
    }
    delete window.__auraliaE2EOriginalFetch;
    delete window.__auraliaE2ETransactions;
    return transactions;
  });
}

async function latestBuildJob() {
  return browser.execute(async () => {
    const token = sessionStorage.getItem("auralia-token") ?? "";
    const response = await fetch("/v1/bootstrap", {
      headers: { authorization: `Bearer ${token}` },
    });
    if (!response.ok) throw new Error(`Bootstrap failed (${response.status})`);
    const snapshot = await response.json();
    return snapshot.build_jobs.at(-1) ?? null;
  });
}

describe("Auralia Editor browser automation workflow", () => {
  before(async () => {
    const session = await waitForAutomationSession();
    if (!isTauri()) await browser.url(`${session.url}/#token=${session.token}`);
    await browser.setWindowSize(1600, 1000);
    await $('[data-testid="editor-shell"]').waitForDisplayed();
    await $('[data-testid="loading-state"]').waitForExist({ reverse: true });

    const theme = await browser.execute(
      () => document.documentElement.dataset.theme,
    );
    if (theme !== "dark") {
      await $('[data-testid="theme-toggle"]').click();
      await browser.waitUntil(
        async () =>
          (await browser.execute(
            () => document.documentElement.dataset.theme,
          )) === "dark",
      );
    }
  });

  it("links real resources across Browser, Document, and Inspector", async () => {
    await selectAndVerify("PlayDemo");
    await selectAndVerify("DemoTone");
  });

  it("implicitly previews and commits a property on blur with exact undo and redo", async () => {
    const tone = await selectAndVerify("DemoTone");
    const before = readFileSync(sourceFile, "utf8");
    const beforeRevision = await authoringRevision();
    const current = Number(before.match(/gain_db\s+(-?[\d.]+)dB/)?.[1] ?? -9);
    const next = current === -7 ? -8 : -7;

    for (const legacyId of ["preview-property", "apply-property"]) {
      if (await $(`[data-testid="${legacyId}"]`).isExisting()) {
        throw new Error(
          `Legacy Inspector action is still present: ${legacyId}`,
        );
      }
    }
    const legacyActions = await browser.execute(() =>
      [...document.querySelectorAll('[data-testid="inspector"] button')]
        .map((button) => button.textContent?.trim())
        .filter((label) => label === "Preview" || label === "Apply"),
    );
    if (legacyActions.length) {
      throw new Error(
        `Legacy Preview/Apply actions remain: ${legacyActions.join(", ")}`,
      );
    }

    await beginTransactionCapture();
    const input = await $(
      '[data-testid="inspector"] input[aria-label="gain_db"]',
    );
    await input.click();
    await browser.execute(
      (field, value) => {
        const setter = Object.getOwnPropertyDescriptor(
          Object.getPrototypeOf(field),
          "value",
        )?.set;
        if (!setter) throw new Error("gain_db native value setter missing");
        setter.call(field, String(value));
        field.dispatchEvent(new window.Event("input", { bubbles: true }));
      },
      input,
      next,
    );
    await browser.pause(150);
    if (readFileSync(sourceFile, "utf8") !== before) {
      throw new Error(
        "Editing an active Inspector draft mutated source before blur",
      );
    }

    await browser.execute((field) => field.blur(), input);
    await browser.waitUntil(() =>
      readFileSync(sourceFile, "utf8").includes(`gain_db ${next}dB;`),
    );
    const committed = readFileSync(sourceFile, "utf8");
    if (committed === before)
      throw new Error("Implicit property commit did not mutate source");

    let committedRevision = beforeRevision;
    await browser.waitUntil(async () => {
      committedRevision = await authoringRevision();
      return committedRevision !== beforeRevision;
    });
    if (
      (await $('[data-testid="central-editor"]').getAttribute(
        "data-resource-id",
      )) !== tone.id ||
      (await $('[data-testid="inspector"]').getAttribute(
        "data-resource-id",
      )) !== tone.id
    ) {
      throw new Error("Property commit lost the selection-driven ResourceId");
    }

    await $('button[aria-label="Undo"]').click();
    await browser.waitUntil(
      async () =>
        readFileSync(sourceFile, "utf8") === before &&
        (await authoringRevision()) === beforeRevision,
    );
    await $('button[aria-label="Redo"]').click();
    await browser.waitUntil(
      async () =>
        readFileSync(sourceFile, "utf8") === committed &&
        (await authoringRevision()) === committedRevision,
    );

    const transactions = await endTransactionCapture();
    const propertyTransactions = transactions.filter(
      (request) =>
        request.command?.type === "set_property" &&
        request.command.resource_id === tone.id &&
        request.command.property === "gain_db",
    );
    if (
      propertyTransactions.length !== 2 ||
      propertyTransactions[0].preview !== true ||
      propertyTransactions[1].preview !== false ||
      !propertyTransactions[1].preview_id ||
      !propertyTransactions[1].preview_hash
    ) {
      throw new Error(
        `Blur did not use the Host preview/commit contract: ${JSON.stringify(propertyTransactions)}`,
      );
    }
    const historyTransactions = transactions
      .filter((request) => ["undo", "redo"].includes(request.command?.type))
      .map((request) => request.command.type);
    if (historyTransactions.join(",") !== "undo,redo") {
      throw new Error(
        `Undo/Redo did not use the Host command API: ${historyTransactions}`,
      );
    }
    await shot("01-content-dark.png");
  });

  it("starts with a compact drawer and does not advertise unfinished workspaces or raw JSON", async () => {
    const drawer = await $(
      'section[aria-label="Diagnostics and execution drawer"]',
    );
    if (
      !(await drawer.getAttribute("class")).split(/\s+/).includes("collapsed")
    ) {
      throw new Error("Bottom drawer must be collapsed by default");
    }
    if (await $('[data-testid^="panel-"]').isExisting()) {
      throw new Error(
        "A bottom panel is mounted while the drawer is collapsed",
      );
    }

    for (const testId of [
      "nav-mixer",
      "nav-controls",
      "nav-states",
      "nav-switches",
      "nav-categories",
      "nav-snapshots",
      "nav-localization",
      "nav-timeline",
      "nav-spatial",
    ]) {
      if (await $(`[data-testid="${testId}"]`).isExisting()) {
        throw new Error(
          `Unfinished workspace remains in normal navigation: ${testId}`,
        );
      }
    }

    const rawJson = await browser.execute(() => {
      const candidates = [
        ...document.querySelectorAll(
          '[data-testid="editor-shell"] pre, [data-testid="editor-shell"] code',
        ),
      ];
      return candidates
        .map((candidate) => candidate.textContent?.trim() ?? "")
        .filter((text) => {
          if (!(text.startsWith("{") || text.startsWith("["))) return false;
          try {
            return typeof JSON.parse(text) === "object";
          } catch {
            return false;
          }
        });
    });
    if (rawJson.length) {
      throw new Error(
        `Raw JSON is visible in the authoring UI: ${rawJson.join("\n")}`,
      );
    }

    const advertisedBanks = await browser.execute(() => {
      const tab = [
        ...document.querySelectorAll('nav[aria-label="Resource kinds"] button'),
      ].find((button) => button.textContent?.trim() === "Banks");
      return Boolean(tab);
    });
    if (advertisedBanks) {
      throw new Error(
        "A Bank catalog is advertised although the current Host exposes build jobs, not Bank definitions",
      );
    }
    await shot("02-compact-authoring.png");
  });

  it("builds asynchronously and reports verifiable artifact evidence", async () => {
    await $('[data-testid="build-button"]').click();
    const panel = await $('[data-testid="panel-build"]');
    await panel.waitForDisplayed();
    await browser.waitUntil(
      async () => (await panel.getText()).includes("succeeded"),
      { timeout: 120000 },
    );

    let job = await latestBuildJob();
    await browser.waitUntil(async () => {
      job = await latestBuildJob();
      return job?.status === "succeeded";
    });
    if (
      !job?.output ||
      !job.output.includes(".abank") ||
      !existsSync(job.output)
    ) {
      throw new Error(
        `Build artifact is missing: ${job?.output ?? "no output"}`,
      );
    }

    const bytes = readFileSync(job.output);
    const hash = createHash("sha256").update(bytes).digest("hex");
    const size = statSync(job.output).size;
    if (job.artifact_sha256?.toLowerCase() !== hash) {
      throw new Error(
        `Artifact SHA-256 mismatch: Host=${job.artifact_sha256} Disk=${hash}`,
      );
    }
    if (job.artifact_bytes !== size) {
      throw new Error(
        `Artifact size mismatch: Host=${job.artifact_bytes} Disk=${size}`,
      );
    }
    if (!Number.isInteger(job.resource_count) || job.resource_count <= 0) {
      throw new Error(
        `Artifact resource count is invalid: ${job.resource_count}`,
      );
    }

    const panelText = await panel.getText();
    if (
      !panelText.includes(hash.slice(0, 16)) ||
      !panelText.includes(String(job.resource_count))
    ) {
      throw new Error(
        "Build panel does not show the Host artifact hash and resource count",
      );
    }
    const session = await waitForAutomationSession();
    if (!session.token) throw new Error("Automation credential missing");
    await shot("03-build-artifact.png");
  });

  it("persists session-only theme without changing authoring revision", async () => {
    const revision = await authoringRevision();
    const beforeTheme = await browser.execute(
      () => document.documentElement.dataset.theme,
    );
    const expectedTheme = beforeTheme === "dark" ? "light" : "dark";
    await $('[data-testid="theme-toggle"]').click();

    let session;
    await browser.waitUntil(() => {
      try {
        session = JSON.parse(readFileSync(editorSessionFile, "utf8"));
        return session.theme === expectedTheme;
      } catch {
        return false;
      }
    });
    await browser.waitUntil(
      async () =>
        (await browser.execute(
          () => document.documentElement.dataset.theme,
        )) === expectedTheme,
    );
    if ((await authoringRevision()) !== revision) {
      throw new Error("Session theme edit changed authoring revision");
    }

    const collapse = await $('button[aria-label="Collapse bottom drawer"]');
    if (await collapse.isExisting()) await collapse.click();
    await selectAndVerify("DemoTone");
    await shot("04-content-session-theme.png");
  });

  after(async () => {
    const errors = await browser.execute(
      () => window.__auraliaAutomationErrors ?? [],
    );
    if (errors.length) {
      throw new Error(
        `Uncaught frontend errors:\n${JSON.stringify(errors, null, 2)}`,
      );
    }
    if (!isTauri()) {
      const logs = await browser.getLogs("browser");
      const severe = logs.filter((entry) => entry.level === "SEVERE");
      if (severe.length) {
        throw new Error(
          `Browser console errors:\n${JSON.stringify(severe, null, 2)}`,
        );
      }
    }
  });
});
