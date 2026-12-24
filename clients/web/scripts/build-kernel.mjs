import { mkdirSync, rmSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(root, '../..');
const outDir = path.join(root, 'src', 'kernel-wasm');
rmSync(outDir, { recursive: true, force: true });
mkdirSync(outDir, { recursive: true });

const crate = path.join(repo, 'rust', 'crates', 'pattern-kernel');
const relativeOut = path.relative(crate, outDir);
const command = process.platform === 'win32' ? 'wasm-pack.cmd' : 'wasm-pack';
const args = ['build', crate, '--target', 'web', '--release', '--out-dir', relativeOut];
const result = spawnSync(command, args, {
  cwd: repo,
  stdio: 'inherit',
  shell: process.platform === 'win32',
});
if (result.error) {
  console.error(`failed to run wasm-pack: ${result.error.message}`);
  process.exit(1);
}
process.exit(result.status ?? 1);
