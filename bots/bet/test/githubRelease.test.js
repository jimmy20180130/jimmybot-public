const { afterAll, beforeEach, expect, test } = require('bun:test');
const crypto = require('node:crypto');
const { EventEmitter } = require('node:events');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const fc = require('fast-check');
const { fetchManifest, pickRelease } = require('../src/updating/githubRelease');
const { syncFiles } = require('../src/updating/syncFiles');
const { applyUpdate, updateKind } = require('../src/updating/updater');

const DOWNLOADS = 'https://github.com/jimmy20180130/jimmybot-public/releases/download';
const EXE = 'mcf-bet-bot.exe';
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'bet-release-'));
const exePath = path.join(root, EXE);
const logger = { log() {}, warn: text => warnings.push(text) };
let warnings = [];

beforeEach(() => { warnings = []; });
afterAll(() => fs.rmSync(root, { recursive: true, force: true }));

const release = (tag, base = DOWNLOADS) => ({
    tag_name: tag, draft: false,
    assets: [EXE, 'SHA256SUMS'].map(name => ({ name, browser_download_url: `${base}/${tag}/${name}` })),
});

/** GitHub with one published release: sums lists `listed`, the exe download gives `served` */
const github = (tag, { listed = 'new', served = listed, base } = {}) => async url => {
    if (url.startsWith('https://api.github.com/')) return Response.json([release('afk-v99.0.0'), release(tag, base)]);
    if (url.endsWith('/SHA256SUMS')) return new Response(`${crypto.createHash('sha256').update(listed).digest('hex')}  ${EXE}\n`);
    return new Response(served);
};
const check = (fetch, version = '1.0.0') => fetchManifest({ version, exePath, logger, fetch, sleep: async () => {} });

const versions = fc.tuple(fc.nat(3), fc.nat(12), fc.nat(12), fc.option(fc.nat(12)))
    .map(([a, b, c, rc]) => `${a}.${b}.${c}${rc === null ? '' : `-rc.${rc}`}`);

test('the newest bet release the user may get is picked, whatever else the repo holds', () => {
    fc.assert(fc.property(fc.array(versions), versions, (published, current) => {
        const releases = [...published.map(v => release(`bet-v${v}`)), ...['afk-v99.0.0', 'v.99.0.0', 'bet-v99', 'bet-vx.y.z'].map(tag => release(tag)), { ...release('bet-v99.0.0'), draft: true }];
        const allowed = published.filter(v => Bun.semver.order(v, current) > 0 && (current.includes('-') || !v.includes('-')));
        const wanted = allowed.sort(Bun.semver.order).at(-1) ?? null;
        expect(pickRelease(releases, current)?.version ?? null).toBe(wanted);
    }));
});

test('a newer release is offered, also from one candidate to the next, and never forced', async () => {
    for (const [from, to] of [['1.0.0', '1.0.1'], ['1.0.1-rc.1', '1.0.1-rc.2'], ['1.0.1-rc.2', '1.0.1']]) {
        expect(updateKind(await check(github(`bet-v${to}`), from), from)).toBe('optional');
    }
});

test('when GitHub cannot answer the bot starts with the version it has', async () => {
    const answers = [() => { throw new Error('offline'); }, () => new Response('', { status: 503 }), () => new Response('', { status: 403 }), () => new Response('<html>'), () => Response.json({ message: 'x' })];
    const calls = [];
    for (const answer of answers) {
        let count = 0;
        expect(await check(async () => { count++; return answer(); })).toBeNull();
        calls.push(count);
    }
    expect(calls).toEqual([3, 3, 1, 1, 1]);
    expect(warnings).toHaveLength(answers.length);
});

test('a download outside this repo is refused', async () => {
    expect(await check(github('bet-v2.0.0', { base: 'https://example.com' }))).toBeNull();
});

async function update(served, spawn) {
    fs.writeFileSync(exePath, 'old');
    const fetch = github('bet-v2.0.0', { served });
    const manifest = await check(fetch);
    return applyUpdate(manifest.update, { exePath, fetch, logger, spawn, exit: code => code, progress() {}, batLaunch: false, restartGraceMs: 0 });
}
const running = () => Object.assign(new EventEmitter(), { unref() {} });

test('an update replaces the exe and keeps the old one beside it', async () => {
    expect(await update('new', running)).toBe(0);
    expect([exePath, `${exePath}.old`].map(file => fs.readFileSync(file, 'utf8'))).toEqual(['new', 'old']);
});

test('a file that is not the one in SHA256SUMS is refused and the exe stays', async () => {
    await expect(update('changed', () => { throw new Error('must not start'); })).rejects.toThrow('SHA256SUMS');
    expect(fs.readFileSync(exePath, 'utf8')).toBe('old');
    expect(fs.existsSync(`${exePath}.new`)).toBe(false);
});

test('new messages arrive with the exe, edited ones stay, and a broken file is not overwritten', async () => {
    const file = path.join(root, 'locales', 'zh_TW.json');
    const sync = official => syncFiles(null, { root, exePath, official });
    const read = () => JSON.parse(fs.readFileSync(file, 'utf8'));
    await sync({ hi: 'hi', bye: 'bye' });
    expect(read()).toEqual({ hi: 'hi', bye: 'bye' });
    fs.writeFileSync(file, JSON.stringify({ hi: 'mine', bye: 'bye' }));
    await sync({ hi: 'hi 2', bye: 'bye 2', more: 'more' });
    expect(read()).toEqual({ hi: 'mine', bye: 'bye 2', more: 'more' });
    fs.writeFileSync(file, '{ "hi": ');
    await sync({ hi: 'hi 3' });
    expect(fs.readFileSync(file, 'utf8')).toBe('{ "hi": ');
});

test('a write that stops halfway leaves the messages the user edited', async () => {
    const file = path.join(root, 'locales', 'zh_TW.json');
    fs.writeFileSync(file, JSON.stringify({ hi: 'mine' }));
    const { writeFileSync } = fs;
    fs.writeFileSync = (target, text) => { writeFileSync(target, text.slice(0, 5)); throw new Error('disk full'); };
    try { await syncFiles(null, { root, exePath, official: { hi: 'hi 4' } }); } finally { fs.writeFileSync = writeFileSync; }
    expect(JSON.parse(fs.readFileSync(file, 'utf8'))).toEqual({ hi: 'mine' });
});
