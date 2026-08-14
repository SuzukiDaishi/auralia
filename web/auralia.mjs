export const MountStage = Object.freeze({
  FetchingIndex: "FetchingIndex",
  ValidatingIndex: "ValidatingIndex",
  FetchingMetadata: "FetchingMetadata",
  DecodingMetadata: "DecodingMetadata",
  PreparingPlugins: "PreparingPlugins",
  Ready: "Ready",
});

const VALID_STAGES = new Set(Object.values(MountStage));

export class AuraliaError extends Error {
  constructor(message, { result = "INTERNAL_ERROR", stage = null, resourceId = null, cause } = {}) {
    super(message, { cause });
    this.name = "AuraliaError";
    this.result = result;
    this.stage = stage;
    this.resourceId = resourceId;
  }
}

/** HTTP byte-range provider with a standards-permitted full-download cache fallback. */
export class HttpRangeProvider {
  constructor(url, { fetch: fetchImpl = globalThis.fetch, signal, onBytes } = {}) {
    if (typeof fetchImpl !== "function") throw new TypeError("fetch is unavailable");
    this.url = url;
    this.fetch = fetchImpl;
    this.signal = signal;
    this.onBytes = onBytes ?? (() => {});
    this.fullDownload = null;
    this.total = null;
  }

  async read(offset, size) {
    if (!Number.isSafeInteger(offset) || offset < 0 || !Number.isSafeInteger(size) || size < 0) {
      throw new TypeError("range offset/size must be non-negative safe integers");
    }
    if (this.fullDownload) return this.#slice(this.fullDownload, offset, size);
    const end = offset + size - 1;
    const response = await this.fetch(this.url, {
      headers: size === 0 ? {} : { Range: `bytes=${offset}-${end}` },
      signal: this.signal,
    });
    if (!response.ok) {
      throw new AuraliaError(`Bank fetch failed with HTTP ${response.status}`, {
        result: "IO_ERROR",
        stage: MountStage.FetchingIndex,
      });
    }
    const bytes = new Uint8Array(await response.arrayBuffer());
    const contentRange = response.headers?.get?.("content-range");
    if (contentRange) {
      const match = /\/([0-9]+)$/.exec(contentRange);
      if (match) this.total = Number(match[1]);
    } else {
      const contentLength = response.headers?.get?.("content-length");
      if (contentLength) this.total = Number(contentLength);
    }
    if (response.status === 206) {
      if (bytes.byteLength !== size) {
        throw new AuraliaError("HTTP Range response length mismatch", {
          result: "IO_ERROR",
          stage: MountStage.FetchingIndex,
        });
      }
      this.onBytes(bytes.byteLength, this.total);
      return bytes;
    }
    this.fullDownload = bytes;
    this.total = bytes.byteLength;
    this.onBytes(bytes.byteLength, this.total);
    return this.#slice(bytes, offset, size);
  }

  #slice(bytes, offset, size) {
    if (offset + size > bytes.byteLength) {
      throw new AuraliaError("Bank range lies outside the downloaded file", {
        result: "INVALID_BANK",
        stage: MountStage.FetchingIndex,
      });
    }
    return bytes.slice(offset, offset + size);
  }
}

/**
 * Promise adapter around an Auralia WASM backend.
 *
 * The injected backend owns the generated WASM glue and implements:
 * create(), mountBank(provider,{onProgress,prepareDefault}), playDefault(handle),
 * and optionally attachAudioWorklet(node.port).
 */
export class Auralia {
  static async create(options = {}) {
    let backend = options.backend;
    if (!backend && options.module) {
      const module = await import(options.module);
      backend = await (module.createAuraliaBackend?.(options) ?? module.default?.(options));
    }
    if (!backend || typeof backend.mountBank !== "function") {
      throw new TypeError("Auralia.create requires a WASM backend or module");
    }
    if (typeof backend.create === "function") await backend.create(options);
    return new Auralia(backend, options);
  }

  constructor(backend, options = {}) {
    this.backend = backend;
    this.fetch = options.fetch ?? globalThis.fetch;
    this.bank = null;
    this.audioNode = null;
  }

  async mountBank(url, { onProgress = () => {}, prepareDefault = true, signal } = {}) {
    let bytesLoaded = 0;
    let bytesTotal = null;
    const emit = (progress) => {
      if (!VALID_STAGES.has(progress.stage)) {
        throw new AuraliaError(`invalid mount stage ${progress.stage}`, {
          result: "INTERNAL_ERROR",
          stage: progress.stage ?? null,
        });
      }
      onProgress({
        stage: progress.stage,
        bytesLoaded: progress.bytesLoaded ?? bytesLoaded,
        bytesTotal: progress.bytesTotal ?? bytesTotal,
        resourcesReady: progress.resourcesReady ?? 0,
        resourcesTotal: progress.resourcesTotal ?? null,
      });
    };
    const provider = new HttpRangeProvider(url, {
      fetch: this.fetch,
      signal,
      onBytes: (count, total) => {
        bytesLoaded += count;
        bytesTotal = total;
      },
    });
    emit({ stage: MountStage.FetchingIndex });
    try {
      const mounted = await this.backend.mountBank(provider, {
        prepareDefault,
        onProgress: emit,
      });
      this.bank = mounted;
      emit({
        stage: MountStage.Ready,
        ...(mounted?.progress ?? {}),
      });
      return mounted;
    } catch (error) {
      if (error instanceof AuraliaError) throw error;
      throw new AuraliaError(error?.message ?? "Bank mount failed", {
        result: error?.result ?? "INTERNAL_ERROR",
        stage: error?.stage ?? null,
        resourceId: error?.resourceId ?? null,
        cause: error,
      });
    }
  }

  async playDefault() {
    if (this.bank == null) {
      throw new AuraliaError("no Bank is mounted", { result: "INVALID_HANDLE" });
    }
    if (typeof this.backend.playDefault !== "function") {
      throw new AuraliaError("backend has no playDefault implementation", {
        result: "UNSUPPORTED_FEATURE",
      });
    }
    return this.backend.playDefault(this.bank);
  }

  async connectAudioWorklet(audioContext, workletUrl = new URL("./auralia-worklet.mjs", import.meta.url)) {
    if (!audioContext?.audioWorklet) throw new TypeError("AudioContext has no AudioWorklet");
    await audioContext.audioWorklet.addModule(workletUrl);
    const node = new AudioWorkletNode(audioContext, "auralia-renderer", {
      outputChannelCount: [2],
    });
    if (typeof this.backend.attachAudioWorklet !== "function") {
      node.disconnect();
      throw new AuraliaError("backend cannot attach to AudioWorklet", {
        result: "UNSUPPORTED_FEATURE",
      });
    }
    await this.backend.attachAudioWorklet(node.port);
    this.audioNode = node;
    return node;
  }
}

export default Auralia;
