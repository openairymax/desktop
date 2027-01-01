import { exportSafeValue, maskSecret, redactSecrets } from '../secret';

describe('maskSecret', () => {
  it('masks short and long secrets without exposing the middle', () => {
    expect(maskSecret(undefined)).toBe('');
    expect(maskSecret('')).toBe('');
    expect(maskSecret('abc123')).toBe('***');
    expect(maskSecret('abcd1234')).toBe('***');
    expect(maskSecret('sk-live-secret-token')).toBe('sk-****oken');
    expect(maskSecret('sk-live-secret-token')).not.toContain('live');
    expect(maskSecret('plain-secret-value')).toBe('****alue');
    expect(maskSecret('plain-secret-value')).not.toContain('secret');
  });
});

describe('export redaction', () => {
  it('removes nested secret keys and secret env pairs', () => {
    const raw = JSON.stringify({
      providers: [{ id: 'p1', apiKey: 'sk-live-secret', baseUrl: 'http://127.0.0.1:2027' }],
      envVars: [
        { key: 'OPENAI_API_KEY', value: 'sk-live-secret' },
        { key: 'AIRY_LOG_LEVEL', value: 'debug' },
      ],
      systemParams: { defaultModel: 'qwen' },
    });
    const safe = exportSafeValue('agentos-config', raw);
    expect(safe).not.toBeNull();
    expect(safe).not.toContain('sk-live-secret');
    expect(safe).not.toContain('apiKey');
    expect(JSON.parse(safe as string).envVars).toEqual([{ key: 'AIRY_LOG_LEVEL', value: 'debug' }]);
    expect(JSON.parse(safe as string).providers[0].baseUrl).toBe('http://127.0.0.1:2027');
  });

  it('drops secret top-level keys and leaves non-json values intact', () => {
    expect(exportSafeValue('agentos-secret', 'plain')).toBeNull();
    expect(exportSafeValue('agentos-endpoint', 'http://127.0.0.1:2027')).toBe(
      'http://127.0.0.1:2027',
    );
    expect(redactSecrets({ password: 'x', keep: 1 })).toEqual({ keep: 1 });
    expect(redactSecrets({ key: 'API_TOKEN', value: 'x' })).toBeUndefined();
    expect(redactSecrets({ env: { key: 'API_TOKEN', value: 'x' }, keep: 1 })).toEqual({ keep: 1 });
  });
});
