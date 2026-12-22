// What this bot knows about the mcfallout.net server: its chat messages, address lookup and warps.
const dns = require('node:dns/promises');
const net = require('node:net');

// Amounts as the server prints them: 1234 or 1,234
const AMOUNT = String.raw`(\d[\d,]*)`;

// Every entry becomes a mineflayer chat pattern, whose capture groups arrive with the `chat:<name>` event
// autocorrect-disable
const PATTERNS = {
    // [player -> you] command arguments
    whisper: /^\[(\w+) *(?:->|→) *[你您]\] *([\p{L}\p{N}_]+) *(.*)$/u,
    getEmerald: new RegExp(String.raw`^\[系統\] 您收到了 +(\S+) +轉帳的 +${AMOUNT} +綠寶石`),
    getCoin: new RegExp(String.raw`^\[系統\] 您收到了 +(\S+) +送來的 +${AMOUNT} +村民錠`),

    epaySuccess: new RegExp(String.raw`^\[系統\] 成功轉帳 +${AMOUNT} +綠寶石 +給 +(\S+)`),
    epayProcessing: /^\[系統\] 正在處理您的其他請求/,
    epayNoMoney: /^\[系統\] 綠寶石不足/,
    epayNotSamePlace: /^\[系統\] 只能轉帳給同一分流的線上玩家/,
    epayNegative: /^\[系統\] 轉帳金額需為正數/,
    cpaySuccess: new RegExp(String.raw`^\[系統\] 轉帳成功! \(使用了 +${AMOUNT} +村民錠`),
    cpayDifferentName: /^\[系統\] 兩次所輸入的玩家名稱不一致/,
    cpayNoMoney: /^\[系統\] 村民錠不足/,
    generalCannotSend: /^\[系統\] 無法傳送訊息/,
    dataBusy: /^\[系統\] 資料忙碌中/,
    // The server refuses every command until it has loaded the player's data
    playerSyncing: /^\[系統\] *正在同步人物資料中/,

    noPermission: /^\[領地\] 您沒有 \S+ 的許可/,
};

const TELEPORT_REQUEST = /^\[系統\] +(\w+) +想要(?:你傳送到 +該玩家|傳送到 +你) +的位置/;

const WARP_POINT = /公共傳送點「([^」]+)」/;

const HIDDEN_CHANNELS = ['閒聊', '公共'];
const HIDDEN_NOTICES = [
    '你的訊息已加入報表', '您的訊息沒有玩家看見', '你進入具有 [訪客權限] 的領地。', '綠寶石資產已達標！',
];
const HIDDEN_NOTICE_PATTERNS = [
    /^優惠.+消失/, /^您有 \d+ 封未讀取的信件/, /^新玩家 .+ 加入了廢土伺服器/, /^村民錠 \d+個 於村綠交易所/, /^<[^>]+> *提供了 *小幫手提示/,
];

const BALANCES = { emerald: /綠寶石.*?＄([\d,]+)元/, coin: /村民錠\s*([\d,]+)個/ };
// autocorrect-enable

const PAY_ERRORS = {
    epayProcessing: '伺服器還在處理上一個請求，請稍後再試',
    epayNoMoney: '綠寶石不足',
    epayNotSamePlace: '找不到玩家，或玩家在別的分流',
    epayNegative: '金額必須大於 0',
    cpayDifferentName: '兩次輸入的玩家名稱不同',
    cpayNoMoney: '村民錠不足',
    generalCannotSend: '伺服器不讓機器人傳送訊息',
    dataBusy: '伺服器忙碌中，請稍後再試',
    playerSyncing: '伺服器還在載入人物資料，沒有轉帳',
};

const parseNumber = text => Number(String(text ?? '').replaceAll(',', ''));

/** Messages not worth forwarding to Discord: anything outside a '[channel] text' line, public chat and routine notices. */
function isNoise(message) {
    const [, channel, text] = /^\[([^\]]+)\]\s*(.+)/.exec(message.trim()) ?? [];
    if (!channel || HIDDEN_CHANNELS.includes(channel)) return true;
    return channel === '系統'
        && (HIDDEN_NOTICES.some(notice => text.startsWith(notice)) || HIDDEN_NOTICE_PATTERNS.some(pattern => pattern.test(text)));
}

function componentText(component) {
    if (typeof component === 'string') return component;
    return [component?.text ?? '', ...(component?.extra ?? []).map(componentText)].join('');
}

/** The bot's own balance, which the server shows above the player list; null while it cannot be read. */
function getBalance(bot, currency) {
    const header = componentText(bot?.tablist?.header).replace(/§./g, '');
    const shown = BALANCES[currency].exec(header);
    return shown && parseNumber(shown[1]);
}

/** Answers a teleport request: admins are accepted, everyone else is refused. Returns whether the message was one. */
function handleTpa(message, admins, say, log = () => {}) {
    const [, player] = TELEPORT_REQUEST.exec(message) ?? [];
    if (!player) return false;
    const accepted = admins.map(admin => String(admin).toLowerCase()).includes(player.toLowerCase());
    log(`${accepted ? 'Accepted' : 'Refused'} the teleport request of ${player}`);
    say(accepted ? '/tok' : '/tno');
    return true;
}

/** JIMMYBOT_COMMIT is defined when an exe is built; a run from source has none. */
const onlineMessage = (code, version) =>
    `Jimmy Bot 已上線 (${code}-${version}-${typeof JIMMYBOT_COMMIT === 'undefined' ? 'dev' : JIMMYBOT_COMMIT})`;

const publicDns = new dns.Resolver();
publicDns.setServers(['1.1.1.1', '8.8.8.8']);

const orNull = lookup => lookup.catch(() => null);
// The system resolver first; some home routers do not answer SRV queries, so a public one is the fallback
const findService = async name => (await orNull(dns.resolveSrv(name))) ?? orNull(publicDns.resolveSrv(name));
const findAddress = async host => (await orNull(dns.lookup(host)))?.address ?? (await orNull(publicDns.resolve4(host)))?.[0] ?? host;

/** Where to connect for a server name: { host, port, address }, following its SRV record. Never rejects. */
async function resolveServer(host, port) {
    if (host === 'localhost' || net.isIP(host)) return { host, port, address: host };
    const records = (await findService(`_minecraft._tcp.${host}`)) ?? [];
    const [service] = records.toSorted((a, b) => a.priority - b.priority || b.weight - a.weight);
    const target = service ? { host: service.name, port: service.port } : { host, port };
    return { ...target, address: await findAddress(target.host) };
}

const WARP_ATTEMPTS = 3;
const WARP_TIMEOUT_MS = 15_000;
const WARP_COOLDOWN_MS = 3000;
const WARP_COOLDOWNS = 10;
const CHUNKS_TIMEOUT_MS = 2000;
const MOVED_BLOCKS = 1;

const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

/** Sends the command once and resolves to 'arrived', 'refused', 'cooldown', 'disconnected' or 'timeout'. */
function tryWarp(bot, command, say) {
    const from = bot.entity.position.clone();
    const [, warp] = /^\/(?:warp|pw|pwarp) +(\S+)/i.exec(command) ?? [];
    return new Promise((resolve, reject) => {
        let timer;
        let finished = false;
        const finish = outcome => {
            finished = true;
            clearTimeout(timer);
            bot.off('forcedMove', onMove);
            bot.off('messagestr', onMessage);
            bot.off('end', onEnd);
            resolve(outcome);
        };
        const onMove = () => {
            const { position } = bot.entity;
            // After a server switch the first position is a placeholder at the origin
            const isPlaceholder = position.x === 0 && position.y === 0 && position.z === 0;
            if (!isPlaceholder && position.distanceTo(from) > MOVED_BLOCKS) finish('arrived');
        };
        const onMessage = message => {
            if (!message.startsWith('[系統]')) return; // Players can write in every other channel
            const [, arrivedAt] = WARP_POINT.exec(message) ?? [];
            if (arrivedAt && arrivedAt.toLowerCase() !== warp?.toLowerCase()) return; // Late message of an earlier warp
            if (/已抵達|已傳送/.test(message)) finish('arrived');
            else if (message.includes('找不到安全的落地點')) finish('refused');
            else if (message.includes('指令冷卻中')) finish('cooldown');
        };
        const onEnd = () => finish('disconnected');
        bot.on('forcedMove', onMove);
        bot.on('messagestr', onMessage);
        bot.on('end', onEnd);
        // The chat queue may hold the command back, so the wait starts once it is sent
        Promise.resolve(say(command)).then(() => {
            if (!finished) timer = setTimeout(finish, WARP_TIMEOUT_MS, 'timeout');
        }).catch(err => { reject(err); finish(); });
    });
}

/**
 * Sends a warp command and waits until the server has moved the bot.
 * @param {import('mineflayer').Bot} bot
 * @param {string} command
 * @param {{ say: (message: string) => Promise<unknown>, logger: { info: Function, warn: Function }, isConnected: () => boolean }} deps
 * @returns {Promise<boolean | null>} whether it arrived; null when the connection was lost on the way
 */
async function warpTo(bot, command, { say, logger, isConnected }) {
    let cooldowns = 0;
    for (let attempt = 1; attempt <= WARP_ATTEMPTS;) {
        logger.info(`傳送到站位: ${command}`);
        const outcome = await tryWarp(bot, command, say);
        if (outcome === 'disconnected' || !isConnected()) return null;
        if (outcome === 'refused') return false;
        if (outcome === 'arrived') {
            await Promise.race([bot.waitForChunksToLoad(), sleep(CHUNKS_TIMEOUT_MS)]);
            return isConnected() ? true : null;
        }
        if (outcome === 'cooldown' && cooldowns++ < WARP_COOLDOWNS) await sleep(WARP_COOLDOWN_MS);
        else attempt++;
        if (!isConnected()) return null;
    }
    logger.warn(`${command} 沒有把機器人傳走`);
    return false;
}

module.exports = { getBalance, handleTpa, isNoise, onlineMessage, parseNumber, PATTERNS, PAY_ERRORS, resolveServer, warpTo };
