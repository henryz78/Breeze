(() => {
  const {
    Headers,
    AbortController,
    AbortSignal,
    Request,
    Response,
    fetch,
    fs,
    FSError,
    native,
    console,
    bridge,
    URL,
    URLSearchParams,
    Blob,
    File,
    FormData,
    crypto,
    uuidv4,
    TextEncoder,
    TextDecoder,
    Buffer,
    structuredClone,
    fronting,
  } = globalThis.__web;

  // Temporal 按需加载（70_temporal_lazy.js），这里只转发，不能提前读取。
  Object.defineProperty(globalThis.__web, "Temporal", {
    configurable: true,
    enumerable: true,
    get: () => globalThis.Temporal,
  });

  globalThis.Headers = Headers;
  globalThis.AbortController = AbortController;
  globalThis.AbortSignal = AbortSignal;
  globalThis.Request = Request;
  globalThis.Response = Response;
  globalThis.fetch = fetch;
  globalThis.fs = fs;
  globalThis.FSError = FSError;
  globalThis.native = native;
  globalThis.console = console;
  globalThis.bridge = bridge;
  globalThis.URL = URL;
  globalThis.URLSearchParams = URLSearchParams;
  globalThis.Blob = Blob;
  globalThis.File = File;
  globalThis.FormData = FormData;
  globalThis.crypto = crypto;
  globalThis.uuidv4 = uuidv4;
  globalThis.TextEncoder = TextEncoder;
  globalThis.TextDecoder = TextDecoder;
  globalThis.Buffer = Buffer;
  globalThis.structuredClone = structuredClone;
  globalThis.fronting = fronting;
})();
