import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { expect, test } from 'bun:test';

const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), '..');
const FAST_CHECK = fileURLToPath(import.meta.resolve('fast-check'));
const GOOD = '[general]\nadmins = ["AdminOne"]\n[[bots]]\nusername = "SafeBot"\n';

// CONFIG_PATH is fixed from the working directory when the service loads, so the property runs in a child started in a temp dir.
const SCRIPT = `
  const fs = require('node:fs');
  const fc = require(${JSON.stringify(FAST_CHECK)});
  const svc = require(${JSON.stringify(path.join(ROOT, 'src/configuration/configService.js'))});
  const toml = require('node:module').createRequire(${JSON.stringify(path.join(ROOT, 'package.json'))})('smol-toml');
  const parses = text => { try { toml.parse(text); return true; } catch { return false; } };
  const brokenFiles = () => fs.readdirSync('.').filter(f => f.startsWith('config.toml.broken-'));
  const onDisk = fc.oneof(fc.constant(${JSON.stringify(GOOD)}), fc.string(), fc.constant('broken = [unclosed'));
  fc.assert(fc.property(onDisk, text => {
    for (const f of brokenFiles()) fs.rmSync(f);
    fs.writeFileSync('config.toml', ${JSON.stringify(GOOD)});
    const cfg = svc.readConfig();
    svc.writeConfig(cfg);
    const lastGood = fs.readFileSync('config.toml.bak', 'utf8');
    fs.writeFileSync('config.toml', text);
    svc.writeConfig(cfg);
    const bak = fs.readFileSync('config.toml.bak', 'utf8');
    if (parses(text)) return bak === text && brokenFiles().length === 0;
    return bak === lastGood && brokenFiles().length === 1 && fs.readFileSync(brokenFiles()[0], 'utf8') === text;
  }), { numRuns: 60 });
  fs.writeSync(1, 'property held');
`;

test('config.toml.bak is always the last config that parsed, and a broken config.toml is kept aside instead', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'bet-bak-'));
  const child = Bun.spawn([process.execPath, '-e', SCRIPT], { cwd: dir, stdout: 'pipe', stderr: 'pipe' });
  const [out, err, code] = await Promise.all([new Response(child.stdout).text(), new Response(child.stderr).text(), child.exited]);
  expect({ code, err, out: out.trim() }).toEqual({ code: 0, err: '', out: 'property held' });
});
