import fs from 'node:fs';
import path from 'node:path';
import { describe, it, expect } from 'vitest';

const SRC_ROOT = path.resolve(process.cwd(), 'src');
const LIB_RS = path.resolve(process.cwd(), 'src-tauri/src/lib.rs');

function walk(dir: string, files: string[]): void {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === '__tests__') continue;
      walk(full, files);
    } else if (/\.(ts|tsx)$/.test(entry.name)) {
      files.push(full);
    }
  }
}

function collectInvokedCommands(): string[] {
  const files: string[] = [];
  walk(SRC_ROOT, files);
  const commands = new Set<string>();
  const pattern = /invoke\s*\(\s*['"`]([^'"`$]+)['"`]/g;
  for (const file of files) {
    const source = fs.readFileSync(file, 'utf8');
    for (const match of source.matchAll(pattern)) {
      commands.add(match[1]);
    }
  }
  return [...commands].sort();
}

function collectRegisteredCommands(): Set<string> {
  const source = fs.readFileSync(LIB_RS, 'utf8');
  const block = source.match(/generate_handler!\[([\s\S]*?)\]/);
  const registered = new Set<string>();
  if (!block) return registered;
  for (const match of block[1].matchAll(/::\s*([A-Za-z_][A-Za-z0-9_]*)/g)) {
    registered.add(match[1]);
  }
  return registered;
}

describe('Tauri invoke registry', () => {
  it('registers every command invoked by frontend', () => {
    const invoked = collectInvokedCommands();
    const registered = collectRegisteredCommands();

    expect(invoked.length).toBeGreaterThan(0);
    expect(registered.size).toBeGreaterThan(0);
    expect(invoked).toContain('call_tool');
    for (const command of invoked) {
      expect(registered.has(command), `unregistered invoke command: ${command}`).toBe(true);
    }
  });

  it('routes market searches through gateway JSON-RPC', () => {
    const invoked = collectInvokedCommands();
    expect(invoked.filter((command) => command.startsWith('market.'))).toEqual([]);
  });
});
