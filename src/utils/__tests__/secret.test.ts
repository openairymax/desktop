import { maskSecret } from '../secret';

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
