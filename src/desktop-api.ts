import { invoke } from "@tauri-apps/api/core";

type ApiRequestInit = {
  method?: string;
  headers?: Record<string, string>;
  body?: string | Blob | null;
};

type BridgeResponse = {
  status: number;
  contentType: string;
  body: string;
  base64: boolean;
};

export type ApiResponse = {
  readonly ok: boolean;
  readonly status: number;
  json(): Promise<any>;
  text(): Promise<string>;
  dataUrl(): Promise<string>;
};

function isTauri() {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function decodeBase64(value: string) {
  const binary = window.atob(value);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return bytes;
}

function blobBase64(blob: Blob) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error ?? new Error("Cannot read image"));
    reader.onload = () => {
      const value = String(reader.result ?? "");
      resolve(value.slice(value.indexOf(",") + 1));
    };
    reader.readAsDataURL(blob);
  });
}

class DesktopResponse implements ApiResponse {
  readonly ok: boolean;

  constructor(private readonly response: BridgeResponse) {
    this.ok = response.status >= 200 && response.status < 300;
  }

  get status() {
    return this.response.status;
  }

  async text() {
    if (!this.response.base64) return this.response.body;
    return new TextDecoder().decode(decodeBase64(this.response.body));
  }

  async json() {
    return JSON.parse(await this.text());
  }

  async dataUrl() {
    if (this.response.base64) {
      return `data:${this.response.contentType};base64,${this.response.body}`;
    }
    const encoded = window.btoa(unescape(encodeURIComponent(this.response.body)));
    return `data:${this.response.contentType};base64,${encoded}`;
  }
}

export async function apiFetch(path: string, init: ApiRequestInit = {}): Promise<ApiResponse> {
  if (!isTauri()) {
    throw new Error("SpatialLume requires the Tauri desktop runtime");
  }

  const contentType = Object.entries(init.headers ?? {}).find(
    ([name]) => name.toLowerCase() === "content-type",
  )?.[1];
  let bodyText: string | null = null;
  let bodyBase64: string | null = null;
  if (typeof init.body === "string") bodyText = init.body;
  else if (init.body instanceof Blob) bodyBase64 = await blobBase64(init.body);

  const response = await invoke<BridgeResponse>("api_request", {
    request: {
      method: init.method ?? "GET",
      path,
      contentType: contentType ?? null,
      bodyText,
      bodyBase64,
    },
  });
  return new DesktopResponse(response);
}
