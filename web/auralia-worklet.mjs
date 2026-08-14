class AuraliaRendererProcessor extends AudioWorkletProcessor {
  constructor(options) {
    super(options);
    this.renderer = null;
    this.port.onmessage = async ({ data }) => {
      if (data?.type === "attach") {
        try {
          const factory = globalThis.createAuraliaWorkletRenderer;
          if (typeof factory !== "function") throw new Error("worklet renderer factory is absent");
          this.renderer = await factory(data.options ?? {}, this.port);
          this.port.postMessage({ type: "attached" });
        } catch (error) {
          this.port.postMessage({ type: "error", message: error?.message ?? String(error) });
        }
      }
    };
  }

  process(_inputs, outputs) {
    const output = outputs[0];
    if (!this.renderer) {
      for (const channel of output) channel.fill(0);
      return true;
    }
    try {
      // Browser block size is authoritative and may vary; the renderer receives it every call.
      this.renderer.render(output[0].length, output);
    } catch (error) {
      for (const channel of output) channel.fill(0);
      this.port.postMessage({ type: "error", message: error?.message ?? String(error) });
      this.renderer = null;
    }
    return true;
  }
}

registerProcessor("auralia-renderer", AuraliaRendererProcessor);
