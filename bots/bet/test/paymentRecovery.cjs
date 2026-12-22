const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const assert = require('node:assert/strict');
const { EventEmitter } = require('node:events');
const root = path.resolve(process.env.BOT_ROOT || path.join(__dirname, '..'));
const sandbox = fs.mkdtempSync(path.join(os.tmpdir(), 'mcf-payment-'));
fs.cpSync(path.join(root, 'locales'), path.join(sandbox, 'locales'), { recursive: true });
process.chdir(sandbox);
const load = file => require(path.join(root, file));
const db = load('src/database/index.js');
const User = load('src/models/user.js');
const PlayerStats = load('src/models/playerStats.js');
const BetRecord = load('src/models/betRecord.js');
const SignIn = load('src/models/signIn.js');
const { pay } = load('src/minecraft/payService.js');
const BetService = load('src/minecraft/betService.js');
const uuid = '0123456789abcdef0123456789abcdef';
User.create({ playeruuid: uuid, playerid: 'Alice', discordid: '123456789012345678' });
let passed = 0, failed = 0, id = 0;
function context(mode = 'epayNoMoney') {
    const ctx = new EventEmitter();
    ctx.key = `test${++id}`;
    ctx.logs = []; ctx.messages = []; ctx.notices = []; ctx.syncs = []; ctx.transfers = [];
    ctx.logger = Object.fromEntries(['info', 'debug', 'warn', 'error'].map(k => [k, text => ctx.logs.push(text)]));
    ctx.bot = new EventEmitter();
    ctx.bot.players = { Alice: { uuid } };
    ctx.bot.tablist = { header: { text: /* autocorrect-disable */ '綠寶石 ＄1,000,000元 村民錠 1,000個' /* autocorrect-enable */ } };
    ctx.bot.waitForTicks = async () => {};
    ctx.mode = mode;
    ctx.say = async message => {
        ctx.messages.push(message);
        if (/^\/(pay|cointrans) /.test(message)) {
            ctx.transfers.push(message);
            if (ctx.mode === 'throw') throw new Error('unknown transport failure');
            if (ctx.mode === 'sendFailed') return { success: false, error: new Error('chat failure') };
            if (ctx.mode === 'offlineSend') return { success: false, error: Object.assign(new Error('offline'), { code: 'offline', definitelyNotSent: true }) };
            queueMicrotask(() => {
                if (ctx.mode === 'silent') return;
                if (ctx.mode === 'timeout') ctx.bot.emit('end');
                else if (ctx.mode === 'success') {
                    if (message.startsWith('/pay ')) {
                        const [, target, amount] = message.split(' ');
                        ctx.bot.emit('chat:epaySuccess', [[amount, target]]);
                    } else ctx.bot.emit('chat:cpaySuccess', [['7']]);
                } else ctx.bot.emit(`chat:${ctx.mode}`, [['failure']]);
            });
        }
        return { success: true };
    };
    ctx.on('paymentNotification', notice => ctx.notices.push(notice));
    ctx.on('sync', (...args) => ctx.syncs.push(args));
    ctx.pay = (...args) => pay(ctx, ...args);
    ctx.config = () => ({ emin: 1, emax: 1000, cmax: 100 });
    ctx.perks = () => ({ bonusOdds: 0, daily: { e: 12, c: 7 } });
    ctx.games = [{ id: 'normal', name: 'Test', maxPayout: () => 185, play: async () => ({ payout: 185, odds: 1.85 }) }];
    return ctx;
}
const wallet = (ctx, column = 'emerald') => PlayerStats.get(uuid, ctx.key)[column];
async function test(name, fn) {
    try { await fn(); passed++; console.log(`PASS ${name}`); }
    catch (err) { failed++; console.log(`FAIL ${name}: ${err.message.split('\n')[0]}`); }
}
(async () => {
    await test('definite-emerald-failure-credits-full-payout-and-notifies-both', async () => {
        const ctx = context();
        const result = await ctx.pay('Alice', 185, 'emerald');
        assert.equal(result.delivery, 'wallet');
        assert.equal(wallet(ctx), 185);
        assert.ok(ctx.messages.some(m => m.startsWith('/m Alice ') && m.includes('錢包') && m.includes('185')));
        assert.equal(ctx.notices[0].discordId, '123456789012345678');
        assert.ok(ctx.notices[0].message.includes('錢包'));
        assert.equal(ctx.syncs.filter(([kind]) => kind === 'wallet').length, 1);
        assert.equal(ctx.bot.listenerCount('chat:epayNoMoney'), 0);
    });
    await test('coin-failure-credits-correct-wallet-and-stops-confirmation', async () => {
        const ctx = context('cpayNoMoney');
        await ctx.pay('Alice', 7, 'coin');
        assert.equal(wallet(ctx, 'coin'), 7); assert.equal(wallet(ctx), 0);
        assert.ok(!ctx.messages.includes('Alice'));
    });
    await test('all-explicit-rejections-credit-once', async () => {
        for (const code of ['epayNotSamePlace', 'epayProcessing', 'generalCannotSend', 'dataBusy', 'cpayDifferentName']) {
            const ctx = context(code), currency = code.startsWith('cpay') ? 'coin' : 'emerald';
            await ctx.pay('Alice', 7, currency);
            assert.equal(wallet(ctx, currency), 7, code);
        }
    });
    await test('offline-before-send-credits-wallet', async () => {
        const ctx = context(); ctx.bot = null;
        await ctx.pay('Alice', 185, 'emerald');
        assert.equal(wallet(ctx), 185);
    });
    await test('queue-offline-before-send-credits-wallet', async () => {
        const ctx = context('offlineSend'); await ctx.pay('Alice', 185, 'emerald');
        assert.equal(wallet(ctx), 185);
        const { ChatQueue } = load('src/minecraft/chat.js');
        const result = await new ChatQueue({ bot: null }).say('test');
        assert.equal(result.error.definitelyNotSent, true);
    });
    await test('stalled-coin-confirmation-times-out-without-credit', async () => {
        const ctx = context('silent'); ctx.bot.waitForTicks = () => new Promise(() => {});
        const original = global.setTimeout;
        let watchdog;
        global.setTimeout = (fn, ms, ...args) => original(fn, ms === 10000 ? 10 : ms, ...args);
        let timedOutBeforeWatchdog = true;
        watchdog = original(() => { timedOutBeforeWatchdog = false; ctx.bot.emit('end'); }, 100);
        ctx.on('paymentNotification', () => clearTimeout(watchdog));
        try {
            await assert.rejects(ctx.pay('Alice', 7, 'coin'), e => e.code === 'timeout');
            assert.ok(timedOutBeforeWatchdog, 'coin waitForTicks blocked timeout');
            assert.equal(wallet(ctx, 'coin'), 0); assert.ok(!ctx.messages.includes('Alice'));
        } finally { clearTimeout(watchdog); global.setTimeout = original; }
    });
    await test('timeout-no-credit-no-second-transfer-and-notifies', async () => {
        const ctx = context('timeout');
        await assert.rejects(ctx.pay('Alice', 185, 'emerald'), e => e.code === 'timeout');
        assert.equal(wallet(ctx), 0); assert.equal(ctx.transfers.length, 1);
        assert.ok(ctx.notices[0].message.includes('不確定'));
    });
    await test('unknown-transport-and-chat-errors-never-credit', async () => {
        for (const mode of ['throw', 'sendFailed']) {
            const ctx = context(mode);
            await assert.rejects(ctx.pay('Alice', 185, 'emerald'), e => e.code === 'timeout');
            assert.equal(wallet(ctx), 0);
        }
    });
    await test('successful-payment-does-not-credit', async () => {
        const ctx = context('success'); await ctx.pay('Alice', 185, 'emerald');
        assert.equal(wallet(ctx), 0); assert.equal(ctx.notices.length, 0);
    });
    await test('invalid-payment-does-not-credit-or-send', async () => {
        const ctx = context();
        for (const [amount, currency] of [[-1, 'emerald'], [NaN, 'coin'], [1, 'invalid']]) {
            await assert.rejects(ctx.pay('Alice', amount, currency));
        }
        assert.equal(wallet(ctx), 0); assert.equal(ctx.transfers.length, 0);
    });
    for (const [mode, paymentStatus, credit] of [['epayNoMoney', 'wallet', 185], ['timeout', 'uncertain', 0], ['success', 'paid', 0]]) {
        await test(`draw-${mode}-preserves-valid-record-and-result-event`, async () => {
            const ctx = context(mode);
            const result = await new BetService(ctx).place({ player: 'Alice', amount: 100, currency: 'emerald' });
            assert.equal(result.status, 'settled'); assert.equal(result.paymentStatus, paymentStatus);
            assert.equal(Number(BetRecord.get(result.betuuid).result), 185);
            assert.equal(wallet(ctx), credit); assert.equal(ctx.transfers.length, 1);
            // The real MinecraftBot._onPayment branch must send the settled result to Discord and sync.
            const MinecraftBot = load('src/minecraft/bot.js');
            ctx.bets = { place: async () => result }; ctx.deposits = { cancel: () => false };
            const events = []; ctx.on('bet', data => events.push(data));
            await MinecraftBot.prototype._onPayment.call(ctx, 'Alice', 100, 'emerald');
            assert.equal(events.length, 1);
            assert.ok(ctx.syncs.some(([kind, data]) => kind === 'bet' && data.betuuid === result.betuuid));
            const embed = load('src/discord/embeds.js').betRecordEmbed(result).toJSON();
            if (paymentStatus !== 'paid') assert.equal(embed.fields[0].name, '付款狀態');
        });
    }
    await test('out-of-range-refund-failure-credits-principal-not-valid-bet', async () => {
        const ctx = context();
        const result = await new BetService(ctx).place({ player: 'Alice', amount: 1001, currency: 'emerald' });
        assert.equal(result.status, 'refunded'); assert.equal(wallet(ctx), 1001);
        assert.equal(BetRecord.getStats({ bot: ctx.key }).totalBets, 0);
        assert.ok(!ctx.messages.some(m => m.includes('已退回')));
    });
    await test('pre-draw-failure-refund-credits-wallet', async () => {
        const ctx = context(); ctx.games[0].play = async () => { throw Object.assign(new Error('draw failed'), { stage: 'click' }); };
        await new BetService(ctx).place({ player: 'Alice', amount: 100, currency: 'emerald' });
        assert.equal(wallet(ctx), 100); assert.equal(ctx.transfers.length, 1);
        assert.equal(BetRecord.getStats({ bot: ctx.key }).totalBets, 0);
    });
    await test('wallet-withdrawal-recredits-exactly-once', async () => {
        const ctx = context(); PlayerStats.updateWallet(uuid, ctx.key, { eChange: 123 });
        await load('src/minecraft/commands/wallet.js').execute(ctx, { sender: 'Alice', playeruuid: uuid });
        assert.equal(wallet(ctx), 123); assert.equal(ctx.notices.length, 1);
    });
    await test('wallet-timeout-does-not-restore-balance', async () => {
        const ctx = context('timeout'); PlayerStats.updateWallet(uuid, ctx.key, { eChange: 123 });
        await load('src/minecraft/commands/wallet.js').execute(ctx, { sender: 'Alice', playeruuid: uuid });
        assert.equal(wallet(ctx), 0); assert.equal(ctx.transfers.length, 1);
    });
    await test('signin-failure-credits-both-once-and-prevents-retry', async () => {
        const ctx = context('dataBusy');
        const cmd = load('src/minecraft/commands/signIn.js');
        const args = { sender: 'Alice', playeruuid: uuid, user: User.getByUuid(uuid) };
        await cmd.execute(ctx, args); await cmd.execute(ctx, args);
        assert.equal(wallet(ctx), 12); assert.equal(wallet(ctx, 'coin'), 7);
        assert.equal(ctx.transfers.length, 2);
        const claim = SignIn.parseRewardAmount(SignIn.getTodayRecord(uuid, ctx.key).rewardAmount);
        assert.equal(claim.status.e, 'paid'); assert.equal(claim.status.c, 'paid');
    });
    await test('notification-failure-does-not-repeat-credit', async () => {
        const ctx = context(); ctx.on('paymentNotification', () => { throw new Error('notification failed'); });
        await ctx.pay('Alice', 185, 'emerald'); assert.equal(wallet(ctx), 185);
    });
    await test('signin-timeout-prevents-retry-without-credit', async () => {
        const ctx = context('timeout'); ctx.perks = () => ({ daily: { e: 12, c: 0 } });
        const cmd = load('src/minecraft/commands/signIn.js');
        const args = { sender: 'Alice', playeruuid: uuid, user: User.getByUuid(uuid) };
        await cmd.execute(ctx, args); await cmd.execute(ctx, args);
        assert.equal(wallet(ctx), 0); assert.equal(ctx.transfers.length, 1);
        assert.equal(SignIn.parseRewardAmount(SignIn.getTodayRecord(uuid, ctx.key).rewardAmount).status.e, 'uncertain');
    });
    await test('wallet-write-failure-keeps-valid-bet-without-refunding-principal', async () => {
        const ctx = context(); const update = PlayerStats.updateWallet;
        PlayerStats.updateWallet = () => { throw new Error('database write failed'); };
        try {
            const result = await new BetService(ctx).place({ player: 'Alice', amount: 100, currency: 'emerald' });
            assert.equal(result.status, 'settled'); assert.equal(result.paymentStatus, 'failed');
            assert.equal(Number(BetRecord.get(result.betuuid).result), 185);
            assert.equal(ctx.transfers.length, 1); assert.equal(wallet(ctx), 0);
            assert.ok(ctx.notices[0].message.includes('尚未存入'));
        } finally { PlayerStats.updateWallet = update; }
    });
    await test('unresolved-player-does-not-credit-another-wallet-and-notifies-in-game', async () => {
        const ctx = context(); ctx.bot = null;
        const data = load('src/accountLinking/minecraftDataService.js'), resolve = data.resolveUuid;
        data.resolveUuid = async () => null;
        try {
            await assert.rejects(ctx.pay('Bob', 7, 'coin'));
            assert.equal(wallet(ctx, 'coin'), 0);
            assert.ok(ctx.messages.some(m => m.startsWith('/m Bob ') && m.includes('尚未存入')));
        } finally { data.resolveUuid = resolve; }
    });
    await test('discord-dm-sends-to-linked-player-and-handles-closed-dm', async () => {
        const DiscordBot = load('src/discord/discordBot.js');
        let recipient, payload, warnings = 0;
        const fake = { client: { users: { fetch: async id => { recipient = id; return { send: async body => { payload = body; } }; } } }, logger: { warn() { warnings++; } } };
        const send = notice => DiscordBot.prototype.sendPaymentNotification.call(fake, notice);
        await send({ discordId: '123', target: 'Alice', message: 'credited' });
        assert.equal(recipient, '123'); assert.equal(payload.content, 'credited');
        fake.client.users.fetch = async () => { throw new Error('closed DM'); };
        await send({ discordId: '123', target: 'Alice', message: 'credited' });
        await send({ target: 'Alice', message: 'credited' }); assert.equal(warnings, 2);
        assert.match(fs.readFileSync(path.join(root, 'index.js'), 'utf8'), /mc\.on\('paymentNotification', notice => discord\.sendPaymentNotification\(notice\)\)/);
    });
    // The server answers "[系統] 正在同步人物資料中 ... 請稍候"
    const { ChatQueue } = load('src/minecraft/chat.js');
    const { PATTERNS } = load('src/minecraft/gameServer.js');
    const queueCtx = () => {
        const q = new EventEmitter();
        q.sentAt = []; q.refused = []; q.logs = [];
        q.logger = Object.fromEntries(['info', 'debug', 'warn', 'error'].map(k => [k, text => q.logs.push(text)]));
        q.bot = { chat: m => q.sentAt.push([m, Date.now()]) };
        q.on('commandSyncing', m => q.refused.push(m));
        q.chat = new ChatQueue(q); q.chat.syncWait = 50;
        return q;
    };
    const until = async (fn, ms = 5000) => { const end = Date.now() + ms; while (!fn()) { if (Date.now() > end) throw new Error('timeout waiting'); await new Promise(r => setTimeout(r, 10)); } };
    await test('syncing-pattern-matches-server-message', async () => {
        assert.ok(PATTERNS.playerSyncing.test('[系統] 正在同步人物資料中 ... 請稍候'));
        assert.ok(!PATTERNS.playerSyncing.test('<Steve> [系統] 正在同步人物資料中'));
    });
    await test('queue-pauses-then-resends-refused-command-once', async () => {
        const q = queueCtx();
        await q.chat.say('/m Alice hi');
        q.chat.onSyncing();
        assert.deepEqual(q.refused, ['/m Alice hi']);
        assert.ok(q.chat.busy());
        await until(() => q.sentAt.length === 2);
        assert.equal(q.sentAt[1][0], '/m Alice hi');
        assert.ok(q.sentAt[1][1] - q.sentAt[0][1] >= 50, 'waited for the pause');
        q.chat.onSyncing(); // The resent attempt is rejected too: resend again (up to 3 times)
        await until(() => q.sentAt.length === 3);
    });
    await test('queue-gives-up-after-retries-and-ignores-plain-chat', async () => {
        const q = queueCtx(); q.chat.syncWait = 1;
        await q.chat.say('/m Alice hi');
        for (let i = 0; i < 4; i++) { await until(() => q.sentAt.length === i + 1); q.chat.onSyncing(); }
        await new Promise(r => setTimeout(r, 1200));
        assert.equal(q.sentAt.length, 4); // the original 1 + 3 resends
        const q2 = queueCtx();
        await q2.chat.say('hello'); q2.chat.onSyncing();
        assert.deepEqual(q2.refused, []); // Ordinary chat is not a command and is not taken as a rejection
    });
    await test('queue-does-not-resend-when-caller-handles-it-and-skips-cancelled', async () => {
        const q = queueCtx();
        await q.chat.say('/pay Alice 5', { retryOnSync: false });
        q.chat.onSyncing();
        assert.deepEqual(q.refused, ['/pay Alice 5']);
        const r = await q.chat.say('/pay Alice 5', { isCancelled: () => true });
        assert.equal(r.error.definitelyNotSent, true);
        await new Promise(r => setTimeout(r, 1200));
        assert.equal(q.sentAt.length, 1);
    });
    const withFastSync = async fn => {
        const original = global.setTimeout;
        global.setTimeout = (f, ms, ...a) => original(f, ms >= 60000 ? 5 : ms, ...a); // Shorten the SYNC_WAIT / guard timers
        try { await fn(); } finally { global.setTimeout = original; }
    };
    // ctx.say mock: the first n /pay get "syncing", later ones succeed
    const syncingCtx = (refusals, then = 'success') => {
        const ctx = context(then);
        const say = ctx.say;
        let left = refusals;
        ctx.say = async (message, opts) => {
            if (/^\/(pay|cointrans) /.test(message) && left > 0) {
                left--; ctx.messages.push(message); ctx.transfers.push(message);
                queueMicrotask(() => ctx.emit('commandSyncing', message));
                return { success: true };
            }
            return say(message, opts);
        };
        return ctx;
    };
    await test('payment-retries-after-syncing-and-succeeds', async () => withFastSync(async () => {
        const ctx = syncingCtx(1);
        const r = await ctx.pay('Alice', 185, 'emerald');
        assert.equal(r.success, true); assert.notEqual(r.delivery, 'wallet');
        assert.equal(ctx.transfers.length, 2); assert.equal(wallet(ctx), 0); assert.equal(ctx.notices.length, 0);
        assert.equal(ctx.listenerCount('commandSyncing'), 0);
    }));
    await test('payment-still-syncing-after-retries-credits-wallet', async () => withFastSync(async () => {
        const ctx = syncingCtx(99);
        const r = await ctx.pay('Alice', 185, 'emerald');
        assert.equal(r.delivery, 'wallet'); assert.equal(wallet(ctx), 185);
        assert.equal(ctx.transfers.length, 4); // the original 1 + 3 retries
    }));
    await test('coin-refused-by-syncing-does-not-send-confirmation-name', async () => withFastSync(async () => {
        const ctx = syncingCtx(1);
        const r = await ctx.pay('Alice', 7, 'coin');
        assert.equal(r.success, true);
        // The rejected attempt was not followed by the confirm-name step (or the name would become public chat); the mock succeeds right after /cointrans
        assert.deepEqual(ctx.messages, ['/cointrans Alice 7', '/cointrans Alice 7']);
    }));
    await test('disconnect-while-waiting-for-sync-credits-wallet', async () => withFastSync(async () => {
        const ctx = syncingCtx(1, 'silent');
        ctx.on('commandSyncing', () => setImmediate(() => ctx.bot.emit('end')));
        const r = await ctx.pay('Alice', 185, 'emerald');
        assert.equal(r.delivery, 'wallet'); assert.equal(wallet(ctx), 185); assert.equal(ctx.transfers.length, 1);
    }));
    console.log(`RESULT ${passed} passed, ${failed} failed`);
    process.exitCode = failed ? 1 : 0;
})().finally(() => { db.close(); process.chdir(root); fs.rmSync(sandbox, { recursive: true, force: true }); });
