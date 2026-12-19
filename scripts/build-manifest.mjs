#!/usr/bin/env node
// Build manifest.json from snow930/SnowMod-X99BIOS common/boards.json + GitHub Releases API JSON.
// Usage:
//   node scripts/build-manifest.mjs --boards ../common/boards.json --releases releases.json --out manifest.json
//   (optional: --repo <SnowMod-X99BIOS checkout>; defaults to the parent of the boards file's directory)
//
// The manifest is the single index the Safe Flasher reads for online firmware selection.
// Every asset carries the GitHub-computed sha256 digest; the app verifies it after download.

import fs from 'node:fs';
import path from 'node:path';

function arg(name, fallback) {
  const i = process.argv.indexOf('--' + name);
  return i >= 0 && process.argv[i + 1] ? process.argv[i + 1] : fallback;
}

const boardsPath = arg('boards');
const releasesPath = arg('releases');
const outPath = arg('out', 'manifest.json');
const repoRoot = arg('repo', path.resolve(path.dirname(boardsPath), '..'));
if (!boardsPath || !releasesPath) {
  console.error('usage: node scripts/build-manifest.mjs --boards <boards.json> --releases <releases.json> [--out manifest.json]');
  process.exit(2);
}

const boards = JSON.parse(fs.readFileSync(boardsPath, 'utf8'));
const releases = JSON.parse(fs.readFileSync(releasesPath, 'utf8'));

// Asset names are not globally unique across releases (e.g. TID3ZH.* exists in both
// X99-TITANIUM-D3-V1.21 and X99-TI-D3-PLUS), so key the index by (releaseTag, name).
// The board's release tag comes from the README download link (one tag per board).
const assetsByTagAndName = new Map();
const nameCounts = new Map();
for (const rel of releases) {
  for (const a of rel.assets || []) {
    if (!a.digest || !a.digest.startsWith('sha256:')) continue;
    assetsByTagAndName.set(rel.tag_name + '\u0000' + a.name, {
      name: a.name,
      size: a.size,
      sha256: a.digest.slice('sha256:'.length).toLowerCase(),
      url: a.browser_download_url,
      releaseTag: rel.tag_name,
    });
    nameCounts.set(a.name, (nameCounts.get(a.name) || 0) + 1);
  }
}
const duplicateNames = [...nameCounts].filter(([, n]) => n > 1).map(([n]) => n);
if (duplicateNames.length) console.log('duplicate asset names (resolved by README release tag):', duplicateNames.join(', '));

function boardReleaseTag(boardId) {
  const readme = path.join(repoRoot, boardId, 'README.md');
  if (!fs.existsSync(readme)) return null;
  const text = fs.readFileSync(readme, 'utf8');
  const tags = [...new Set([...text.matchAll(/releases\/download\/([^\/\s)]+)\//g)].map((m) => m[1]))];
  return tags.length === 1 ? tags[0] : null;
}

const entries = [];
const unmatched = [];
for (const b of boards.boards || []) {
  const images = b.images || {};
  const names = [...new Set([...(images.all_8m || []), ...(images.all_rom || []), images.primary_8m, images.def_8m].filter(Boolean))];
  const releaseTag = boardReleaseTag(b.board);
  const variants = names.map((name) => {
    const a = releaseTag ? assetsByTagAndName.get(releaseTag + '\u0000' + name) : null;
    if (!a) return null;
    const role =
      name === images.primary_8m ? 'bios_8m_primary' :
      name === images.def_8m ? 'bios_8m_default' :
      (images.all_rom || []).includes(name) ? 'full_rom' : 'other';
    return { name, role, size: a.size, sha256: a.sha256, url: a.url };
  }).filter(Boolean);
  if (variants.length === 0) unmatched.push(b.board);
  const fp = b.flash_precheck || {};
  entries.push({
    id: b.board,
    name: b.board,
    fid: b.fid || fp.fid || null,
    status: b.status || 'unknown',
    sockets: b.sockets ?? fp.expected_sockets ?? null,
    expectedMemory: fp.expected_memory || null,
    expectedProductRegex: fp.expected_product_regex || null,
    sharedFidSiblings: fp.shared_fid_siblings || [],
    pcbCheckNote: fp.pcb_check_note || '',
    variants,
  });
}

const manifest = {
  schemaVersion: 1,
  generatedAt: new Date().toISOString(),
  source: 'snow930/SnowMod-X99BIOS common/boards.json + GitHub Releases asset digests',
  boardCount: entries.length,
  boards: entries,
};
fs.writeFileSync(outPath, JSON.stringify(manifest, null, 2) + '\n');
console.log('manifest:', outPath, 'boards:', entries.length, 'withVariants:', entries.filter(e => e.variants.length).length, 'unmatched:', unmatched.length);
if (unmatched.length) console.log('unmatched:', unmatched.join(', '));
