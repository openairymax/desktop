import { maskSecret } from '../secret';

describe('maskSecret', () => {
  it('masks short and long secrets without exposing the middle', () => {
    expect(maskSecret(undefined)).toBe('');
    expect(maskSecret('abc123')).toBe('***');
    expect(maskSecret('sk-live-secret-token')).toBe('sk***en');
    expect(maskSecret('sk-live-secret-token')).not.toContain('live');
  });
});
