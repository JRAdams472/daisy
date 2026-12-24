import { copyFileSync, mkdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(root, '../..');
const names = ['skirt.json', 'bodice.json', 'trouser.json'];
mkdirSync(path.join(root, 'public', 'patterns'), { recursive: true });
for (const name of names) {
  copyFileSync(path.join(repo, 'data', 'patterns', name), path.join(root, 'public', 'patterns', name));
}
console.log(`synced ${names.length} canonical starter patterns`);
