import { afterAll, beforeAll, describe, expect, test } from 'bun:test';
import { EventEmitter } from 'node:events';
import fs from 'node:fs';
import { createRequire } from 'node:module';
import os from 'node:os';
import path from 'node:path';
import { PassThrough } from 'node:stream';
import { withFakeClock } from './fakeClock.js';

const require = createRequire(import.meta.url);
const ROOT = path.resolve(import.meta.dir, '..');
const ORIG_CWD = process.cwd();
const SANDBOX = fs.mkdtempSync(path.join(os.tmpdir(), 'mcf-bet-review-'));
fs.cpSync(path.join(ROOT, 'locales'), path.join(SANDBOX, 'locales'), { recursive: true });
fs.writeFileSync(
    path.join(SANDBOX, 'config.toml'),
    [
        '[general]',
        'admins = ["AdminOne"]',
        '[discord]',
        'discordBotToken = "tok"',
        'discordApplicationID = "100000000000000001"',
        '[[bots]]',
        'username = "BetAlpha"',
        'host = "127.0.0.1"',
        'emin = 10',
        'emax = 1000',
        'cmin = 1',
        'cmax = 100',
        'eodds = 1.85',
        'codds = 1.85',
        '',
    ].join('\n'),
    'utf8',
);

const load = rel => require(path.join(ROOT, rel));

let db;
let User;
let PlayerStats;
let Rank;
let SignIn;
let BetRecord;
let pay;
let BetService;
let ChatQueue;
let MinecraftBot;
let normalGame;
let world;
let gameSettings;
let startConsole;
let DiscordBot;
let settingsCmd;
let rolesCmd;
let walletCmd;
let linkCmd;
let signInCmd;
let mcWalletCmd;
let linkService;
let recordFilters;
let updater;
let configService;

beforeAll(() => {
    process.chdir(SANDBOX);
    db = load('src/database/index.js');
    User = load('src/models/user.js');
    PlayerStats = load('src/models/playerStats.js');
    Rank = load('src/models/rank.js');
    SignIn = load('src/models/signIn.js');
    BetRecord = load('src/models/betRecord.js');
    ({ pay } = load('src/minecraft/payService.js'));
    BetService = load('src/minecraft/betService.js');
    ({ ChatQueue } = load('src/minecraft/chat.js'));
    MinecraftBot = load('src/minecraft/bot.js');
    normalGame = load('src/minecraft/games/normal.js');
    world = load('src/minecraft/world.js');
    gameSettings = load('src/minecraft/games/settings.js');
    ({ startConsole } = load('src/runtime/console.js'));
    DiscordBot = load('src/discord/discordBot.js');
    settingsCmd = load('src/discord/commands/slash/settings.js');
    rolesCmd = load('src/discord/commands/slash/roles.js');
    walletCmd = load('src/discord/commands/slash/wallet.js');
    linkCmd = load('src/discord/commands/slash/link.js');
    signInCmd = load('src/minecraft/commands/signIn.js');
    mcWalletCmd = load('src/minecraft/commands/wallet.js');
    linkService = load('src/accountLinking/linkService.js');
    recordFilters = load('src/discord/recordFilters.js');
    updater = load('src/updating/updater.js');
    configService = load('src/configuration/configService.js');
});

afterAll(() => {
    try { db?.close(); } catch { }
    process.chdir(ORIG_CWD);
    fs.rmSync(SANDBOX, { recursive: true, force: true });
});

const quietLogger = () => ({ info() {}, debug() {}, warn() {}, error() {}, log() {} });

function makeInteraction(userId, subcommand, opts = {}, focused = null) {
    const replies = [];
    const responded = [];
    const client = new EventEmitter();
    client.users = { send: async () => {} };
    return {
        replies,
        responded,
        client,
        user: { id: userId, username: 'Tester' },
        deferReply: async () => {},
        editReply: async payload => { replies.push(payload); },
        reply: async payload => { replies.push(payload); },
        respond: async choices => { responded.push(choices); },
        options: {
            getSubcommand: () => subcommand,
            getFocused: () => focused,
            getString: name => (Object.hasOwn(opts, name) ? opts[name] : null),
            getInteger: name => (Object.hasOwn(opts, name) ? opts[name] : null),
            getNumber: name => (Object.hasOwn(opts, name) ? opts[name] : null),
            getRole: name => (Object.hasOwn(opts, name) ? opts[name] : null),
            getUser: name => (Object.hasOwn(opts, name) ? opts[name] : null),
            getChannel: name => (Object.hasOwn(opts, name) ? opts[name] : null),
        },
    };
}

describe('money path, timers and locks', () => {
    test('PayService clears all timers when transfer settles before say() resumes', async () => {
        const origSet = globalThis.setTimeout;
        const origClear = globalThis.clearTimeout;
        const active = new Set();
        globalThis.setTimeout = (fn, ms, ...args) => {
            // Shorten the post-pay 500ms lock cooldown, track transfer 10s timers
            const handle = origSet((...a) => { active.delete(handle); fn(...a); }, ms === 500 ? 1 : ms, ...args);
            if (ms === 10000) active.add(handle);
            return handle;
        };
        globalThis.clearTimeout = handle => { active.delete(handle); return origClear(handle); };

        try {
            const ctx = new EventEmitter();
            ctx.key = 'timercheck';
            ctx.logger = quietLogger();
            ctx.bot = new EventEmitter();
            ctx.say = async message => {
                // Server replies synchronously while say() is still resolving
                const [, target, amount] = message.split(' ');
                ctx.bot.emit('chat:epaySuccess', [[amount, target]]);
                return { success: true };
            };
            await pay(ctx, 'Alice', 50, 'emerald');
            expect(active.size).toBe(0);
        } finally {
            globalThis.setTimeout = origSet;
            globalThis.clearTimeout = origClear;
        }
    });

    test('PayService deduplicates retryTimer on repeated commandSyncing (no double payout)', async () => {
        const origSet = globalThis.setTimeout;
        globalThis.setTimeout = (fn, ms, ...args) => origSet(fn, ms >= 60000 ? 15 : ms === 500 ? 1 : ms, ...args);
        try {
            const ctx = new EventEmitter();
            ctx.key = 'dedupsync';
            ctx.logger = quietLogger();
            ctx.bot = new EventEmitter();
            const sent = [];
            ctx.say = async message => {
                sent.push(message);
                if (sent.length === 1) {
                    // Two syncing events back-to-back before the retry timer fires
                    queueMicrotask(() => {
                        ctx.emit('commandSyncing', message);
                        ctx.emit('commandSyncing', message);
                    });
                } else {
                    const [, target, amount] = message.split(' ');
                    queueMicrotask(() => ctx.bot.emit('chat:epaySuccess', [[amount, target]]));
                }
                return { success: true };
            };
            await pay(ctx, 'Alice', 25, 'emerald');
            await new Promise(r => origSet(r, 40));
            expect(sent).toEqual(['/pay Alice 25', '/pay Alice 25']);
        } finally {
            globalThis.setTimeout = origSet;
        }
    });

    test('signIn repairs interrupted processing state across restart without double payout', async () => {
        const uuid = '11111111111111111111111111111111';
        User.create({ playeruuid: uuid, playerid: 'RestartPlayer', discordid: '111111111111111111' });
        const botKey = 'restartbot';
        const claim = SignIn.createClaim(uuid, botKey, { e: 50, c: 0 });
        SignIn.updateClaim(claim.id, { e: 50, c: 0, status: { e: 'processing', c: 'skipped' }, errors: { e: null, c: null } });

        const transfers = [];
        const ctx = new EventEmitter();
        ctx.key = botKey;
        ctx.logger = quietLogger();
        ctx.perks = () => ({ bonusOdds: 0, daily: { e: 50, c: 0 } });
        ctx.say = () => {};
        ctx.pay = async (...args) => { transfers.push(args); return { success: true }; };

        await signInCmd.execute(ctx, { sender: 'RestartPlayer', playeruuid: uuid, user: User.getByUuid(uuid) });
        expect(transfers.length).toBe(0);
        const after = SignIn.parseRewardAmount(SignIn.getTodayRecord(uuid, botKey).rewardAmount);
        expect(after.status.e).toBe('uncertain');
    });

    test('bet payout has no double payout on mid-pay disconnect and no lost payout on pre-send disconnect', async () => {
        const uuid = '12121212121212121212121212121212';
        User.create({ playeruuid: uuid, playerid: 'MoneyPlayer', discordid: '121212121212121212' });

        // Mid-pay disconnect: bet record kept, status uncertain, zero wallet credit, only 1 /pay attempt
        const midCtx = new EventEmitter();
        midCtx.key = 'midpaydisc';
        midCtx.logger = quietLogger();
        midCtx.bot = new EventEmitter();
        midCtx.bot.players = { MoneyPlayer: { uuid } };
        midCtx.bot.tablist = { header: { text: /* autocorrect-disable */ '綠寶石 ＄1,000,000元' /* autocorrect-enable */ } };
        midCtx.config = () => ({ emin: 1, emax: 1000, eodds: 1.85 });
        midCtx.perks = () => ({ bonusOdds: 0, daily: { e: 0, c: 0 } });
        midCtx.games = [{ id: 'normal', name: 'Test', maxPayout: () => 185, play: async () => ({ payout: 185, odds: 1.85 }) }];
        midCtx.transfers = [];
        midCtx.say = async message => {
            if (message.startsWith('/pay ')) {
                midCtx.transfers.push(message);
                queueMicrotask(() => midCtx.bot.emit('end'));
            }
            return { success: true };
        };
        midCtx.pay = (...args) => pay(midCtx, ...args);

        const midRes = await new BetService(midCtx).place({ player: 'MoneyPlayer', amount: 100, currency: 'emerald' });
        expect(midRes.status).toBe('settled');
        expect(midRes.paymentStatus).toBe('uncertain');
        expect(Number(BetRecord.get(midRes.betuuid).result)).toBe(185);
        expect(midCtx.transfers).toEqual(['/pay MoneyPlayer 185']);
        expect(PlayerStats.get(uuid, midCtx.key).emerald).toBe(0);

        // Pre-send disconnect (bot already offline when pay runs): credited to wallet exactly once
        const preCtx = new EventEmitter();
        preCtx.key = 'presenddisc';
        preCtx.logger = quietLogger();
        preCtx.bot = null;
        preCtx.say = async () => ({ success: false, error: Object.assign(new Error('offline'), { code: 'offline', definitelyNotSent: true }) });
        preCtx.pay = (...args) => pay(preCtx, ...args);

        const prePay = await preCtx.pay('MoneyPlayer', 185, 'emerald');
        expect(prePay.delivery).toBe('wallet');
        expect(PlayerStats.get(uuid, preCtx.key).emerald).toBe(185);
    });

    test('Discord /wallet mutations share the money lock with in-game wallet claim and reject unknown bots', async () => {
        const adminUuid = '22222222222222222222222222222222';
        const playerUuid = '33333333333333333333333333333333';
        User.create({ playeruuid: adminUuid, playerid: 'AdminOne', discordid: '900000000000000001' });
        User.create({ playeruuid: playerUuid, playerid: 'WalletGuy', discordid: '900000000000000002' });

        // Unknown bot is rejected before creating phantom stats
        const badBot = makeInteraction('900000000000000001', 'add', { bot: 'NoSuchBot', player: 'WalletGuy', eamount: 100 });
        await walletCmd.execute(badBot);
        expect(badBot.replies[0].content).toContain('找不到指定的 BOT');

        // Concurrent in-game claim and Discord /wallet remove serialize under the money lock
        PlayerStats.updateWallet(playerUuid, 'betalpha', { eChange: 100 });
        let releasePay;
        const payStarted = new Promise(resolve => {
            const ctx = new EventEmitter();
            ctx.key = 'betalpha';
            ctx.logger = quietLogger();
            ctx.say = () => {};
            ctx.pay = () => {
                resolve();
                return new Promise(res => { releasePay = () => res({ success: true }); });
            };
            const inGame = mcWalletCmd.execute(ctx, { sender: 'WalletGuy', playeruuid: playerUuid });
            ctx._promise = inGame;
            globalThis.__inGameWallet = inGame;
        });
        await payStarted;

        const dcRemove = makeInteraction('900000000000000001', 'remove', { bot: 'betalpha', player: 'WalletGuy', eamount: 100 });
        const dcPromise = walletCmd.execute(dcRemove);
        releasePay();
        await Promise.all([globalThis.__inGameWallet, dcPromise]);
        delete globalThis.__inGameWallet;

        // Because the in-game claim withdrew 100 first, Discord remove sees 0 and refuses to go negative
        expect(dcRemove.replies[0].content).toContain('不能小於 0');
        expect(PlayerStats.get(playerUuid, 'betalpha').emerald).toBe(0);
    });

    test('ChatQueue prunes expired sent commands and clears them on disconnect', () => withFakeClock(async clock => {
        const ctx = new EventEmitter();
        ctx.logger = quietLogger();
        ctx.bot = { chat() {} };
        const q = new ChatQueue(ctx);
        q.sent.push({ message: '/old', at: clock.date() - 10_000, opts: {}, tries: 0 });
        const origSet = globalThis.setTimeout;
        globalThis.setTimeout = (fn, ms, ...args) => origSet(fn, ms === 1000 ? 1 : ms, ...args);
        try {
            await q.say('/new');
            expect(q.sent.map(c => c.message)).toEqual(['/new']);
            q.clearSent();
            expect(q.sent).toEqual([]);
        } finally {
            globalThis.setTimeout = origSet;
        }
    }));

    test('BetService falls back safely on corrupt config numbers without mutating config.toml', async () => {
        const uuid = '44444444444444444444444444444444';
        User.create({ playeruuid: uuid, playerid: 'CorruptCfgPlayer', discordid: null });
        const beforeConfig = fs.readFileSync(path.join(SANDBOX, 'config.toml'), 'utf8');

        const refunds = [];
        const ctx = new EventEmitter();
        ctx.key = 'corruptcfg';
        ctx.logger = quietLogger();
        ctx.bot = { players: { CorruptCfgPlayer: { uuid } }, tablist: { header: { text: /* autocorrect-disable */ '綠寶石 ＄1,000,000元' /* autocorrect-enable */ } } };
        ctx.games = [normalGame];
        ctx.config = () => ({ emin: 'bad', emax: -5, eodds: 'NaN', cmin: 50, cmax: 10 });
        ctx.perks = () => ({ bonusOdds: Number.NaN, daily: { e: 0, c: 0 } });
        ctx.say = () => {};
        ctx.pay = async (...args) => { refunds.push(args); return { success: true }; };

        const svc = new BetService(ctx);
        // Amount above default emax (1,000,000) is refunded instead of bypassing NaN range check
        const res = await svc._settle({ player: 'CorruptCfgPlayer', amount: 1_000_001, currency: 'emerald' });
        expect(res).toEqual({ status: 'refunded', reason: 'range' });
        expect(refunds.length).toBe(1);
        expect(normalGame.maxPayout({ amount: 100, currency: 'emerald', settings: { eodds: Number.NaN }, bonusOdds: -5 })).toBe(0);
        expect(fs.readFileSync(path.join(SANDBOX, 'config.toml'), 'utf8')).toBe(beforeConfig);
    });

    test('User.linkDiscord normalizes dashed uppercase UUIDs', () => {
        const uuid = 'aa11aa11aa11aa11aa11aa11aa11aa11';
        User.create({ playeruuid: uuid, playerid: 'DashUser' });
        const dashed = 'AA11AA11-AA11-AA11-AA11-AA11AA11AA11';
        User.linkDiscord(dashed, '777777777777777777');
        expect(User.getByUuid(uuid).discordid).toBe('777777777777777777');
    });

    test('world.pressRedstone clears wait timer on denial and keeps lookAt suppressed across overlapping clicks', () => withFakeClock(async clock => {
        const bot = new EventEmitter();
        let turned = 0;
        const realLookAt = async () => { turned++; };
        bot.lookAt = realLookAt;
        bot.blockAt = () => ({ name: 'redstone_wire', position: { x: 1, y: 2, z: 3 } });

        // First click resolves before second click calls lookAt
        let releaseSecond;
        let call = 0;
        bot.activateBlock = async () => {
            call++;
            if (call === 1) {
                await bot.lookAt();
                return;
            }
            await new Promise(res => { releaseSecond = res; });
            await bot.lookAt();
        };

        const p1 = world.pressRedstone(bot, [1, 2, 3]);
        const p2 = world.pressRedstone(bot, [1, 2, 3]);
        await clock.sleep(20);
        // Call 1 finished activateBlock, but call 2 is still running -> lookAt must still be suppressed
        expect(bot.lookAt).not.toBe(realLookAt);
        releaseSecond();
        await Promise.all([p1, p2]);
        expect(turned).toBe(0);
        expect(bot.lookAt).toBe(realLookAt);

        // Early denial clears the 1000ms timer
        const origSet = globalThis.setTimeout;
        const origClear = globalThis.clearTimeout;
        const timers = new Set();
        globalThis.setTimeout = (fn, ms, ...args) => {
            const h = origSet((...a) => { timers.delete(h); fn(...a); }, ms, ...args);
            if (ms === 1000) timers.add(h);
            return h;
        };
        globalThis.clearTimeout = h => { timers.delete(h); return origClear(h); };
        try {
            bot.activateBlock = async () => { queueMicrotask(() => bot.emit('chat:noPermission')); };
            expect(await world.pressRedstone(bot, [1, 2, 3]).catch(e => e)).toBeInstanceOf(Error);
            expect(timers.size).toBe(0);
        } finally {
            globalThis.setTimeout = origSet;
            globalThis.clearTimeout = origClear;
        }

        // waitItemSpawn guards aborted signal and missing client
        const ctrl = new AbortController();
        ctrl.abort();
        expect(await world.waitItemSpawn(bot, { 1: 'win' }, 50, ctrl.signal).catch(e => e)).toBe('cancelled');
        expect(await world.waitItemSpawn({}, { 1: 'win' }, 50).catch(e => e)).toBe('disconnected');
    }));
});

describe('bot lifecycle, config safety and services', () => {
    test('MinecraftBot resets reconnectAttempts on spawn, adds jitter, handles pre-socket errors and TPA via shared helper', () => {
        const mc = new MinecraftBot({ username: 'BetAlpha', host: '127.0.0.1' });
        mc.logger = quietLogger();
        const d1 = mc._reconnectDelay('closed');
        const d2 = mc._reconnectDelay('closed');
        expect(d1).toBeGreaterThanOrEqual(2500);
        expect(d1).toBeLessThanOrEqual(5000);
        expect(d2).toBeGreaterThanOrEqual(5000);
        expect(d2).toBeLessThanOrEqual(10000);
        expect(mc.reconnectAttempts).toBe(2);

        mc._onSpawn();
        expect(mc.reconnectAttempts).toBe(0);
        mc.stopAutoMessages?.();
        mc.stopAutoMessages = null;

        // Shared handleTpa accepts admin and rejects non-admin
        const said = [];
        mc.say = msg => said.push(msg);
        mc._onMessage({ toString: () => '[系統] AdminOne 想要傳送到 你 的位置', toAnsi: () => '' });
        mc._onMessage({ toString: () => '[系統] RandomGuy 想要傳送到 你 的位置', toAnsi: () => '' });
        expect(said).toEqual(['/tok', '/tno']);

        // Pre-socket auth error triggers reconnect via _onEnd
        mc.bot = { _client: { socket: null }, end() {} };
        mc._onError(new Error('429 rate limited'));
        expect(mc.bot).toBeNull();
        expect(mc.reconnectTimer).not.toBeNull();
        mc.stop();
    });

    test('writeConfig copies config.toml to .bak only while it parses, a broken one is kept aside instead', () => {
        const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mcf-cfg-bak-'));
        try {
            const good = '[general]\nadmins = ["AdminOne"]\n[[bots]]\nusername = "SafeBot"\n';
            const script = `
                const fs = require('node:fs');
                const svc = require(${JSON.stringify(path.join(ROOT, 'src/configuration/configService.js'))});
                fs.writeFileSync('config.toml', ${JSON.stringify(good)});
                const cfg = svc.readConfig();
                svc.writeConfig(cfg);
                const bakAfterFirst = fs.readFileSync('config.toml.bak', 'utf8');
                fs.writeFileSync('config.toml', 'broken = [unclosed');
                cfg.bots[0].username = 'Saved';
                svc.writeConfig(cfg);
                const brokenFiles = fs.readdirSync('.').filter(f => f.startsWith('config.toml.broken-'));
                console.log(JSON.stringify({
                    bakAfterFirst,
                    bakKept: fs.readFileSync('config.toml.bak', 'utf8'),
                    brokenCount: brokenFiles.length,
                    broken: fs.readFileSync(brokenFiles[0], 'utf8'),
                    saved: svc.readConfig().bots[0].username,
                    tmp: fs.readdirSync('.').filter(f => f.endsWith('.tmp')).length,
                }));
            `;
            const proc = Bun.spawnSync([process.execPath, '-e', script], { cwd: dir, stdout: 'pipe', stderr: 'pipe' });
            expect(proc.exitCode).toBe(0);
            const out = JSON.parse(proc.stdout.toString().trim().split('\n').at(-1));
            expect(out.bakKept).toBe(out.bakAfterFirst);
            expect(out.bakKept).toContain('SafeBot');
            expect(out.brokenCount).toBe(1);
            expect(out.broken).toBe('broken = [unclosed');
            expect(out.saved).toBe('Saved');
            expect(out.tmp).toBe(0);
        } finally {
            fs.rmSync(dir, { recursive: true, force: true });
        }
    });

    test('configService preserves broken config.toml, falls back to .bak, and strips UTF-8 BOM', () => {
        const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mcf-cfg-broken-'));
        try {
            const good = '[general]\nadmins = ["AdminOne"]\n[[bots]]\nusername = "SafeBot"\n';
            const script = `
                const fs = require('node:fs');
                const svc = require(${JSON.stringify(path.join(ROOT, 'src/configuration/configService.js'))});
                fs.writeFileSync('config.toml.bak', ${JSON.stringify(good)});
                fs.writeFileSync('config.toml', 'broken = [unclosed');
                const fallback = svc.readConfig();
                fs.writeFileSync('config.toml', '\\uFEFF' + ${JSON.stringify(good)});
                const bom = svc.readConfig();
                const brokenFiles = fs.readdirSync('.').filter(f => f.startsWith('config.toml.broken-'));
                console.log(JSON.stringify({ fallback: fallback.bots[0].username, bom: bom.bots[0].username, brokenCount: brokenFiles.length }));
            `;
            const proc = Bun.spawnSync([process.execPath, '-e', script], { cwd: dir, stdout: 'pipe', stderr: 'pipe' });
            expect(proc.exitCode).toBe(0);
            const out = JSON.parse(proc.stdout.toString().trim().split('\n').at(-1));
            expect(out).toEqual({ fallback: 'SafeBot', bom: 'SafeBot', brokenCount: 1 });
        } finally {
            fs.rmSync(dir, { recursive: true, force: true });
        }
    });

    test('linkService.resolveUser treats a throwing centralLink as unreachable', async () => {
        const uuid = '55555555555555555555555555555555';
        User.create({ playeruuid: uuid, playerid: 'LinkErr', discordid: '555555555555555555' });
        const user = await linkService.resolveUser({
            centralLink: async () => { throw new Error('network down'); },
            emit() {},
        }, uuid, 'LinkErr');
        expect(user.discordid).toBe('555555555555555555');
    });

    test('updater.restartProcess cleans up both exit and error listeners after grace period', async () => {
        const child = new EventEmitter();
        child.unref = () => {};
        let exitCode = null;
        await updater.restartProcess({
            batLaunch: false,
            restartGraceMs: 5,
            spawn: () => child,
            exit: code => { exitCode = code; },
        });
        expect(exitCode).toBe(0);
        expect(child.listenerCount('exit')).toBe(0);
        expect(child.listenerCount('error')).toBe(0);
    });
});

describe('input and trust boundaries', () => {
    test('games/settings blocks prototype pollution and inherited properties', () => {
        const target = {};
        expect(() => gameSettings.setField(target, 'flower', { defaults: {} }, { key: '__proto__.polluted' }, 'yes')).toThrow();
        expect(({}).polluted).toBeUndefined();
        expect(gameSettings.currentValue({}, { key: 'toString', default: 'safe' })).toBe('safe');
    });

    test('console handles extra spaces in >stop and rejects malformed bot indices', () => withFakeClock(async clock => {
        const input = new PassThrough();
        const output = new PassThrough();
        const stopped = [];
        const said = [];
        const warns = [];
        let exited = false;
        const bots = [
            { stop: () => stopped.push(1), say: m => said.push([1, m]) },
            { stop: () => stopped.push(2), say: m => said.push([2, m]) },
        ];
        const rl = startConsole(bots, { warn: m => warns.push(m) }, { input, output, exit: () => { exited = true; } });
        input.write('>stop   2\n');
        input.write('1abc: hello\n');
        input.write('1: ok\n');
        await clock.sleep(20);
        rl.close();
        expect(exited).toBe(false);
        expect(stopped).toEqual([2]);
        expect(said).toEqual([[1, 'ok']]);
        expect(warns.some(w => w.includes('1abc'))).toBe(true);
    }));

    test('DiscordBot disables mentions in sendMsg, strips newlines in relay, and clears interaction timeout', async () => {
        const dc = new DiscordBot();
        dc.logger = quietLogger();
        const sentPayloads = [];
        dc._send = async (_ch, payload) => { sentPayloads.push(payload); };
        await dc.sendMsg('ch1', `\`@everyone\` ${'a'.repeat(2100)}`);
        expect(sentPayloads[0].allowedMentions).toEqual({ parse: [] });
        expect(sentPayloads[0].content.length).toBeLessThanOrEqual(2000);

        const relayed = [];
        dc.on('consoleInput', (botKey, content) => relayed.push([botKey, content]));
        const cfg = configService.readConfig();
        cfg.bots[0].consoleChannelID = '999888777666555444';
        configService.writeConfig(cfg);
        await dc._handleConsoleMessageRelay({
            author: { bot: false, username: 'Mod' },
            channelId: '999888777666555444',
            content: 'line1\nline2\r\nline3',
        });
        expect(relayed).toEqual([['betalpha', 'line1 line2 line3']]);

        // _handleInteraction clears its 2000ms timer when lookup finishes immediately
        const origSet = globalThis.setTimeout;
        const origClear = globalThis.clearTimeout;
        const timers = new Set();
        globalThis.setTimeout = (fn, ms, ...args) => {
            const h = origSet((...a) => { timers.delete(h); fn(...a); }, ms, ...args);
            if (ms === 2000) timers.add(h);
            return h;
        };
        globalThis.clearTimeout = h => { timers.delete(h); return origClear(h); };
        try {
            dc.centralLink = async () => null;
            await dc._handleInteraction({
                user: { id: '888888888888888888' },
                isChatInputCommand: () => false,
                isContextMenuCommand: () => false,
                isAutocomplete: () => false,
                isButton: () => false,
                isModalSubmit: () => false,
                isStringSelectMenu: () => false,
                isUserSelectMenu: () => false,
                isRoleSelectMenu: () => false,
                isChannelSelectMenu: () => false,
                isMentionableSelectMenu: () => false,
            });
            expect(timers.size).toBe(0);
        } finally {
            globalThis.setTimeout = origSet;
            globalThis.clearTimeout = origClear;
        }
    });

    test('/settings bet rejects invalid bounds/odds and unknown bots without rewriting config', async () => {
        const before = configService.readConfig();
        const badOdds = makeInteraction('900000000000000001', 'bet', { bot: 'betalpha', eodds: -1 });
        await settingsCmd.execute(badOdds);
        expect(badOdds.replies[0].content).toContain('0 以上');

        const badRange = makeInteraction('900000000000000001', 'bet', { bot: 'betalpha', emin: 500, emax: 100 });
        await settingsCmd.execute(badRange);
        expect(badRange.replies[0].content).toContain('下限不得大於上限');

        const badBot = makeInteraction('900000000000000001', 'bet', { bot: 'MissingBot', eodds: 2 });
        await settingsCmd.execute(badBot);
        expect(badBot.replies[0].content).toContain('找不到指定的 BOT');

        expect(configService.readConfig().bots[0].eodds).toBe(before.bots[0].eodds);
        expect(configService.readConfig().bots[0].emin).toBe(before.bots[0].emin);
    });

    test('/roles enforces admin check on autocomplete and blocks blank/default renames', async () => {
        const nonAdminAuto = makeInteraction('999999999999999999', 'list', {}, { name: 'rank', value: '' });
        await rolesCmd.autocomplete(nonAdminAuto);
        expect(nonAdminAuto.responded[0]).toEqual([]);

        const def = Rank.ensureDefaultForBot('betalpha');
        const blankEdit = makeInteraction('900000000000000001', 'edit', { rank: String(def.id), name: '   ' });
        await rolesCmd.execute(blankEdit);
        expect(blankEdit.replies[0].content).toContain('名稱');

        const renameDefault = makeInteraction('900000000000000001', 'edit', { rank: String(def.id), name: 'Renamed' });
        await rolesCmd.execute(renameDefault);
        expect(Rank.getById(def.id).displayName).toBe('未綁定');
    });

    test('/link refuses to overwrite an already-linked Minecraft account', async () => {
        const uuid = '66666666666666666666666666666666';
        User.create({ playeruuid: uuid, playerid: 'Victim' });
        const code = linkService.createLinkCode(uuid);
        // Account gets linked elsewhere before old code is redeemed
        User.linkDiscord(uuid, '700000000000000001');

        const hijack = makeInteraction('700000000000000002', null, { code });
        await linkCmd.execute(hijack);
        expect(User.getByUuid(uuid).discordid).toBe('700000000000000001');
    });

    test('autocompleteBots matches case-insensitively and caps at 25 choices', () => {
        const many = Array.from({ length: 30 }, (_, i) => ({ username: `BetBot_${i}` }));
        const all = recordFilters.autocompleteBots(many, 'betbot_');
        expect(all.length).toBe(25);
        expect(all[0]).toEqual({ name: 'BetBot_0', value: 'betbot_0' });
    });
});
