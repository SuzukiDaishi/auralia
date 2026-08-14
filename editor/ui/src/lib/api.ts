import type {
  BuildJob,
  BuildRequest,
  CommandResult,
  EditorCommand,
  EditorSnapshot,
  ProjectLifecycleResponse,
} from "./api.generated";

let token = "";

export class ApiConflictError extends Error {}

export function consumeAutomationToken(): string {
  const fragment = new URLSearchParams(location.hash.slice(1));
  token =
    fragment.get("token") ?? sessionStorage.getItem("auralia-token") ?? "";
  if (token) sessionStorage.setItem("auralia-token", token);
  if (location.hash)
    history.replaceState(null, "", `${location.pathname}${location.search}`);
  return token;
}

export async function bootstrap(): Promise<EditorSnapshot> {
  const response = await fetch("/v1/bootstrap", {
    headers: { authorization: `Bearer ${token}` },
  });
  if (!response.ok) throw new Error(`Bootstrap failed (${response.status})`);
  return response.json();
}

async function projectLifecycle(
  action: "open" | "create" | "close",
  body?: unknown,
): Promise<ProjectLifecycleResponse> {
  const response = await fetch(`/v1/projects/${action}`, {
    method: "POST",
    headers: {
      authorization: `Bearer ${token}`,
      ...(body === undefined ? {} : { "content-type": "application/json" }),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (!response.ok) throw new Error(await response.text());
  return response.json();
}

export function openProject(path: string): Promise<ProjectLifecycleResponse> {
  return projectLifecycle("open", { path });
}

export function createProject(
  parent: string,
  name: string,
): Promise<ProjectLifecycleResponse> {
  return projectLifecycle("create", { parent, name });
}

export function closeProject(): Promise<ProjectLifecycleResponse> {
  return projectLifecycle("close");
}

export async function command(
  snapshot: EditorSnapshot,
  value: EditorCommand,
  preview = false,
  previewReference?: { id: string; hash: string },
  p4Checkout = false,
): Promise<CommandResult> {
  const response = await fetch("/v1/transactions", {
    method: "POST",
    headers: {
      "content-type": "application/json",
      authorization: `Bearer ${token}`,
    },
    body: JSON.stringify({
      command_id: crypto.randomUUID(),
      expected_revisions: snapshot.revisions,
      preview,
      preview_id: previewReference?.id,
      preview_hash: previewReference?.hash,
      p4_checkout: p4Checkout,
      command: value,
    }),
  });
  if (!response.ok) {
    const message = await response.text();
    if (response.status === 409) throw new ApiConflictError(message);
    throw new Error(message);
  }
  return response.json();
}

export async function buildBank(
  snapshot: EditorSnapshot,
  request: BuildRequest = {},
): Promise<BuildJob> {
  const response = await fetch("/v1/build-jobs", {
    method: "POST",
    headers: {
      authorization: `Bearer ${token}`,
      "content-type": "application/json",
    },
    body: JSON.stringify({ ...request, expected_revisions: snapshot.revisions }),
  });
  if (!response.ok) throw new Error(await response.text());
  return response.json();
}

export async function getBuild(id: string): Promise<BuildJob> {
  const response = await fetch(`/v1/build-jobs/${encodeURIComponent(id)}`, {
    headers: { authorization: `Bearer ${token}` },
  });
  if (!response.ok) throw new Error(await response.text());
  return response.json();
}

export async function cancelBuild(id: string): Promise<BuildJob> {
  const response = await fetch(`/v1/build-jobs/${encodeURIComponent(id)}`, {
    method: "DELETE",
    headers: { authorization: `Bearer ${token}` },
  });
  if (!response.ok) throw new Error(await response.text());
  return response.json();
}

export function connectEvents(
  onEvent: (event: unknown) => void,
): WebSocket | null {
  const protocol = location.protocol === "https:" ? "wss:" : "ws:";
  const socket = new WebSocket(`${protocol}//${location.host}/v1/events`);
  if (token)
    socket.addEventListener("open", () =>
      socket.send(JSON.stringify({ type: "authenticate", token })),
    );
  socket.addEventListener("message", (event) =>
    onEvent(JSON.parse(event.data)),
  );
  return socket;
}
