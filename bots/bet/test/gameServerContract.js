// What the bot relies on from src/minecraft/gameServer.js. The private and the public implementation both run these tests.
import { afterEach, describe, expect, mock, spyOn, test } from 'bun:test';
import { EventEmitter } from 'node:events';
import dns from 'node:dns/promises';
import fc from 'fast-check';
import { Vec3 } from 'vec3';
import { withFakeClock } from './fakeClock.js';

const player = fc.stringMatching(/^\w{3,16}$/);
const amount = fc.integer({ min: 1, max: 2_000_000_000 });
const grouped = n => n.toLocaleString('en-US');

// Server text, copied as it is sent
// autocorrect-disable
const PAYMENTS = {
    getEmerald: (who, n) => [`[系統] 您收到了 ${who} 轉帳的 ${n} 綠寶石 (目前擁有 1,234 綠寶石)`, who, n],
    getCoin: (who, n) => [`[系統] 您收到了 ${who} 送來的 ${n} 村民錠. (目前擁有 1,234 村民錠)`, who, n],
    epaySuccess: (who, n) => [`[系統] 成功轉帳 ${n} 綠寶石 給 ${who} (目前擁有 1,234 綠寶石)`, n, who],
    cpaySuccess: (_who, n) => [`[系統] 轉帳成功! (使用了 ${n} 村民錠, 剩餘 1,234 )`, n],
};
const NOTICES = {
    epayProcessing: '[系統] 正在處理您的其他請求, 請稍後',
    epayNoMoney: '[系統] 綠寶石不足, 尚需 500 綠寶石',
    epayNotSamePlace: '[系統] 只能轉帳給同一分流的線上玩家. 請檢查對方的ID與所在分流',
    epayNegative: '[系統] 轉帳金額需為正數',
    cpayDifferentName: '[系統] 兩次所輸入的玩家名稱不一致!',
    cpayNoMoney: '[系統] 村民錠不足, 尚需 5 村民錠. (目前剩餘 1 )',
    generalCannotSend: '[系統] 無法傳送訊息',
    dataBusy: '[系統] 資料忙碌中, 請稍後再試',
    playerSyncing: '[系統] 正在同步人物資料中 ... 請稍候',
    noPermission: '[領地] 您沒有 use 的許可',
};
const NOISE = [
    '<Steve> hi', 'Steve joined the game', '[閒聊] <Steve> hi', '[公共] <Steve> hi', '[系統] 您的訊息沒有玩家看見', '[系統] 您有 3 封未讀取的信件',
    '[系統] 村民錠 5個 於村綠交易所(/pool) 販售可獲得約 綠寶石＄1,234元', '[系統] <Steve> 提供了 小幫手提示',
];
const FORWARDED = [...Object.values(NOTICES), '[Steve -> 您] money', '[系統] Steve 想要傳送到 你 的位置'];
const TELEPORT_REQUESTS = [who => `[系統] ${who} 想要傳送到 你 的位置`, who => `[系統] ${who} 想要你傳送到 該玩家 的位置`];
const balanceHeader = (emerald, coin) => ({ text: '', extra: [{ text: '§a綠寶石 ' }, { text: `＄${emerald}元\n` }, { text: '村民錠 ', extra: [{ text: `${coin}個` }] }] });
const ARRIVED = '[系統] 已抵達 公共傳送點「home」';
const ARRIVED_ELSEWHERE = '[系統] 已抵達 公共傳送點「other」';
const COOLING_DOWN = '[系統] 指令冷卻中';
const NO_SAFE_LANDING = '[系統] 傳送失敗, 找不到安全的落地點';
// autocorrect-enable

const matching = (patterns, text) => Object.keys(patterns).filter(name => patterns[name].test(text));

function testChat({ PATTERNS, PAY_ERRORS, getBalance, handleTpa, isNoise, onlineMessage, parseNumber }) {
    test('a payment message gives the player and the amount, and matches no other pattern', () => {
        fc.assert(fc.property(fc.constantFrom(...Object.keys(PAYMENTS)), player, amount, fc.boolean(), (name, who, n, comma) => {
            const [text, ...captures] = PAYMENTS[name](who, comma ? grouped(n) : String(n));
            expect(matching(PATTERNS, text)).toEqual([name]);
            const [first, second] = PATTERNS[name].exec(text).slice(1);
            expect(first).toBe(captures[0]);
            if (captures.length > 1) expect(second).toBe(captures[1]);
            expect([first, second].map(parseNumber)).toContain(n);
        }));
    });

    test('a whisper gives the sender, the command and its arguments', () => {
        fc.assert(fc.property(player, fc.constantFrom('->', '→'), fc.constantFrom('你', '您'), fc.constantFrom('play', '回來', 'pay_1'), fc.constantFrom('', 'a', 'Steve 100'), (who, arrow, you, command, args) => {
            const captures = PATTERNS.whisper.exec(`[${who} ${arrow} ${you}] ${command} ${args}`);
            expect(captures.slice(1)).toEqual([who, command, args]);
        }));
    });

    test('each notice matches its own pattern only, and never when a player types it', () => {
        for (const [name, text] of Object.entries(NOTICES)) {
            expect(matching(PATTERNS, text)).toEqual([name]);
            expect(matching(PATTERNS, `<Steve> ${text}`)).toEqual([]);
        }
        for (const make of Object.values(PAYMENTS)) expect(matching(PATTERNS, `<Steve> ${make('Alex', '5')[0]}`)).toEqual([]);
    });

    test('every failed payment has a reason to show', () => {
        for (const name of Object.keys(NOTICES).filter(key => key !== 'noPermission')) expect(PAY_ERRORS[name]).toMatch(/\S/);
    });

    test('public chat and routine notices are noise, anything the owner should see is not', () => {
        expect(NOISE.filter(text => !isNoise(text))).toEqual([]);
        expect(FORWARDED.filter(isNoise)).toEqual([]);
    });

    test('the balance is read from the player list header', () => {
        fc.assert(fc.property(amount, amount, (emerald, coin) => {
            const bot = { tablist: { header: balanceHeader(grouped(emerald), grouped(coin)) } };
            expect([getBalance(bot, 'emerald'), getBalance(bot, 'coin')]).toEqual([emerald, coin]);
        }));
        for (const bot of [null, {}, { tablist: {} }, { tablist: { header: { text: 'lobby' } } }]) expect(getBalance(bot, 'emerald')).toBeNull();
    });

    test('teleport requests are accepted from admins in any letter case and refused from others', () => {
        fc.assert(fc.property(player, player, fc.constantFrom(...TELEPORT_REQUESTS), (who, admin, request) => {
            const said = [];
            expect(handleTpa(request(who), [admin.toUpperCase()], text => said.push(text))).toBe(true);
            expect(said).toEqual([who.toLowerCase() === admin.toLowerCase() ? '/tok' : '/tno']);
        }));
        const say = mock();
        expect(handleTpa(`<Steve> ${TELEPORT_REQUESTS[0]('Steve')}`, ['Steve'], say)).toBe(false);
        expect(say).not.toHaveBeenCalled();
    });

    test('the online message names the bot, the version and the build', () => {
        expect(onlineMessage('bet', '1.2.3')).toBe('Jimmy Bot 已上線 (bet-1.2.3-dev)');
    });
}

function testResolveServer({ resolveServer }) {
    const fail = async () => { throw new Error('no answer'); };
    const mockDns = ({ srv = fail, lookup = fail, publicSrv = fail, public4 = fail }) => {
        spyOn(dns, 'resolveSrv').mockImplementation(srv);
        spyOn(dns, 'lookup').mockImplementation(lookup);
        spyOn(dns.Resolver.prototype, 'resolveSrv').mockImplementation(publicSrv);
        spyOn(dns.Resolver.prototype, 'resolve4').mockImplementation(public4);
    };
    afterEach(() => mock.restore());

    test('an IP address and localhost are used as they are', async () => {
        mockDns({});
        for (const host of ['127.0.0.1', '::1', 'localhost']) expect(await resolveServer(host, 25570)).toEqual({ host, port: 25570, address: host });
    });

    test('the SRV record with the lowest priority, then the highest weight, is used', async () => {
        const record = (name, priority, weight) => ({ name, port: 25001, priority, weight });
        mockDns({ srv: async () => [record('backup', 2, 9), record('light', 1, 1), record('heavy', 1, 5)], lookup: async host => ({ address: `ip of ${host}` }) });
        expect(await resolveServer('example.net', 25565)).toEqual({ host: 'heavy', port: 25001, address: 'ip of heavy' });
    });

    test('a public resolver answers when the system one does not, and the name itself is the last resort', async () => {
        mockDns({ publicSrv: async () => [{ name: 'node', port: 25002, priority: 0, weight: 0 }], public4: async () => ['192.0.2.1'] });
        expect(await resolveServer('example.net', 25565)).toEqual({ host: 'node', port: 25002, address: '192.0.2.1' });
        mock.restore();
        mockDns({});
        expect(await resolveServer('example.net', 25565)).toEqual({ host: 'example.net', port: 25565, address: 'example.net' });
    });
}

/** A bot standing at (100, 64, 100); reply(bot, n) plays the server's answer to the nth command it is sent. */
export function warp(warpTo, reply, command = '/warp home') {
    const bot = Object.assign(new EventEmitter(), { entity: { position: new Vec3(100, 64, 100) }, waitForChunksToLoad: async () => {} });
    const sent = [];
    let connected = true;
    bot.moveTo = (...at) => { bot.entity.position = new Vec3(...at); bot.emit('forcedMove'); };
    bot.disconnect = () => { connected = false; bot.emit('end'); };
    return withFakeClock(async clock => {
        const say = async () => { sent.push(clock.date()); reply(bot, sent.length); };
        const arrived = await warpTo(bot, command, { say, logger: { info() {}, warn() {} }, isConnected: () => connected });
        return { arrived, sent, listeners: ['forcedMove', 'messagestr', 'end'].map(event => bot.listenerCount(event)) };
    });
}

function testWarp({ warpTo }) {
    test('arrives when the server moves the bot or says so, and leaves no listener behind', async () => {
        for (const reply of [bot => bot.moveTo(5, 70, 5), bot => bot.emit('messagestr', ARRIVED)]) {
            const { arrived, sent, listeners } = await warp(warpTo, reply);
            expect({ arrived, sends: sent.length, listeners }).toEqual({ arrived: true, sends: 1, listeners: [0, 0, 0] });
        }
    });

    test('a player typing the arrival message does not count: the command is sent three times, 15 s apart', async () => {
        const { arrived, sent } = await warp(warpTo, bot => bot.emit('messagestr', `<Steve> ${ARRIVED}`));
        expect({ arrived, sends: sent.length }).toEqual({ arrived: false, sends: 3 });
        for (const i of [1, 2]) expect(sent[i] - sent[i - 1]).toBeGreaterThanOrEqual(15_000);
    });

    test('a late arrival message of another warp does not count', async () => {
        for (const command of ['/warp home', '/pw home', '/pwarp home', '/homes afk']) {
            const { arrived, sent } = await warp(warpTo, bot => bot.emit('messagestr', ARRIVED_ELSEWHERE), command);
            expect({ command, arrived, sends: sent.length }).toEqual({ command, arrived: false, sends: 3 });
        }
    });

    test('a cooldown waits and does not use up an attempt', async () => {
        const { arrived, sent } = await warp(warpTo, (bot, n) => (n > 5 ? bot.moveTo(5, 70, 5) : bot.emit('messagestr', COOLING_DOWN)));
        expect({ arrived, sends: sent.length }).toEqual({ arrived: true, sends: 6 });
        expect(sent[1] - sent[0]).toBeGreaterThanOrEqual(3000);
    });

    test('no safe landing is a failure at once', async () => {
        const { arrived, sent } = await warp(warpTo, bot => bot.emit('messagestr', NO_SAFE_LANDING));
        expect({ arrived, sends: sent.length }).toEqual({ arrived: false, sends: 1 });
    });

    test('a lost connection gives null', async () => {
        const { arrived, sent } = await warp(warpTo, bot => bot.disconnect());
        expect({ arrived, sends: sent.length }).toEqual({ arrived: null, sends: 1 });
    });
}

/** @param {string} name @param {typeof import('../src/minecraft/gameServer.js')} gameServer */
export function testGameServer(name, gameServer) {
    describe(`${name}: chat`, () => testChat(gameServer));
    describe(`${name}: server address`, () => testResolveServer(gameServer));
    describe(`${name}: warp`, () => testWarp(gameServer));
}
