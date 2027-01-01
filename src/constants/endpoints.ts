// AgentRT Gateway 统一契约（唯一权威，不得偏离）：
// - 基础端点：http://localhost:2027
// - JSON-RPC 端点：POST {base}/api/，Content-Type: application/json
// - 请求：{"jsonrpc":"2.0","id":<number>,"method":"<ns>.<method>","params":{...}}
// - 响应：{"jsonrpc":"2.0","result":...,"id":<number>}
// - 无任何 REST 资源路径（无 /api/v1/tasks、/health、/metrics、/api/v1/config）
export const AGENTOS_GATEWAY_HOST = import.meta.env.VITE_AGENTOS_GATEWAY_HOST || 'localhost';
export const AGENTOS_GATEWAY_PORT = Number(import.meta.env.VITE_AGENTOS_GATEWAY_PORT) || 2027;
export const AGENTOS_GATEWAY_URL = `http://${AGENTOS_GATEWAY_HOST}:${AGENTOS_GATEWAY_PORT}`;
export const AGENTOS_WS_URL = `ws://${AGENTOS_GATEWAY_HOST}:${AGENTOS_GATEWAY_PORT}`;

// 校验并规范化网关地址：只允许 http/https，去掉尾部斜杠
export function normalizeGatewayUrl(raw: string): string {
  const trimmed = raw.trim();
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    throw new Error('Invalid gateway URL: expected http:// or https:// URL');
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    throw new Error('Invalid gateway URL: only http:// and https:// are allowed');
  }
  if (!parsed.hostname) {
    throw new Error('Invalid gateway URL: host is required');
  }
  return trimmed.replace(/\/+$/, '');
}

// 读取当前生效网关地址：优先已保存设置，否则默认 SSoT
export function currentGatewayUrl(): string {
  const saved =
    typeof localStorage !== 'undefined' ? localStorage.getItem('agentos-endpoint') : null;
  if (saved) {
    try {
      return normalizeGatewayUrl(saved);
    } catch {
      return AGENTOS_GATEWAY_URL;
    }
  }
  return AGENTOS_GATEWAY_URL;
}