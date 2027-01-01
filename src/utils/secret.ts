const SECRET_KEY = /(api[_-]?key|token|secret|password|passwd|credential|authorization)/i;

export function maskSecret(value?: string): string {
  if (!value) return '';
  if (value.length <= 8) return '***';
  const prefix = value.startsWith('sk-') ? 'sk-' : '';
  return `${prefix}****${value.slice(-4)}`;
}

export function isSecretKey(key: string): boolean {
  return SECRET_KEY.test(key);
}

export function redactSecrets(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map(redactSecrets).filter((item) => item !== undefined);
  }
  if (value && typeof value === 'object') {
    const src = value as Record<string, unknown>;
    if (typeof src.key === 'string' && isSecretKey(src.key)) return undefined;
    const out: Record<string, unknown> = {};
    for (const [key, item] of Object.entries(src)) {
      if (isSecretKey(key)) continue;
      const clean = redactSecrets(item);
      if (clean !== undefined) out[key] = clean;
    }
    return out;
  }
  return value;
}

export function exportSafeValue(key: string, raw: string | null): string | null {
  if (raw === null || isSecretKey(key)) return null;
  try {
    const clean = redactSecrets(JSON.parse(raw));
    return clean === undefined ? null : JSON.stringify(clean);
  } catch {
    return raw;
  }
}
