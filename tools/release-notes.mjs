#!/usr/bin/env node
// 从 CHANGELOG.md 生成 GitHub Release 正文。
// 用法：node tools/release-notes.mjs v0.1.3 [--out release-notes.md]
// 规则：取 CHANGELOG 中 `## [<版本>]` 一节（到下一个 `## [` 为止），
//       末尾统一追加指向 CHANGELOG 的链接，保证 Release 页面与仓库内日志一致。
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(scriptDir, '..');
const changelogPath = resolve(repoRoot, 'CHANGELOG.md');

const args = process.argv.slice(2);
let tag = '';
let outFile = '';
for (let i = 0; i < args.length; i += 1) {
  if (args[i] === '--out') {
    outFile = args[i + 1] || '';
    i += 1;
  } else if (!tag) {
    tag = args[i];
  }
}
if (!tag) {
  console.error('用法: node tools/release-notes.mjs <tag> [--out <file>]');
  process.exit(2);
}

const version = tag.replace(/^v/i, '');
const repository = process.env.GITHUB_REPOSITORY || 'MoChen2749/LanPipe';
const text = readFileSync(changelogPath, 'utf8').replace(/\r\n/g, '\n');

const lines = text.split('\n');
const headingPattern = /^## \[([^\]]+)\]/;
let start = -1;
for (let i = 0; i < lines.length; i += 1) {
  const m = headingPattern.exec(lines[i]);
  if (m && m[1].trim() === version) {
    start = i;
    break;
  }
}
if (start < 0) {
  console.error(`CHANGELOG.md 中未找到版本 [${version}] 的条目。`);
  process.exit(1);
}
let end = lines.length;
for (let i = start + 1; i < lines.length; i += 1) {
  if (headingPattern.test(lines[i])) {
    end = i;
    break;
  }
}

const body = lines.slice(start + 1, end).join('\n').trim();
if (!body) {
  console.error(`版本 [${version}] 的更新日志为空。`);
  process.exit(1);
}

const changelogUrl = `https://github.com/${repository}/blob/${tag}/CHANGELOG.md`;
const notes = `## 更新日志\n\n${body}\n\n---\n\n更新日志详情见 [CHANGELOG.md](${changelogUrl})。\n`;

if (outFile) {
  writeFileSync(resolve(process.cwd(), outFile), notes, 'utf8');
} else {
  process.stdout.write(notes);
}
