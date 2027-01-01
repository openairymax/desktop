export function maskSecret(value?: string): string {
  if (!value) return '';
  if (value.length <= 8) return '***';
  const prefix = value.startsWith('sk-') ? 'sk-' : '';
  return `${prefix}****${value.slice(-4)}`;
}
