const fs = require('node:fs');
const readline = require('node:readline');
const { readConfig, writeConfig, CONFIG_PATH } = require('../configuration/configService');
const { readCatalog, fieldsOf, currentValue, parseValue, setField } = require('../minecraft/games/settings');
const BET_DEFAULTS = require('../minecraft/betDefaults');
const { legacySetup } = require('../configuration/legacyConfig');
const { DISCORD_INVITE, SERVER_URL } = require('../licensing/serverKey');
const HAS_LICENSE = Boolean(SERVER_URL);

const isConfigured = config => Boolean(
    config?.discord?.discordBotToken && config?.discord?.discordApplicationID && config?.bots?.some(bot => bot.username)
);

function waitAnyKey(ms) {
    const stdin = process.stdin;
    if (!stdin.isTTY) return Promise.resolve(false);
    return new Promise(resolve => {
        const done = pressed => {
            clearTimeout(timer);
            stdin.off('data', onData);
            stdin.setRawMode?.(false);
            stdin.pause();
            resolve(pressed);
        };
        const onData = data => {
            if (data[0] === 3) process.exit(0);
            done(true);
        };
        const timer = setTimeout(() => done(false), ms);
        stdin.setRawMode?.(true);
        stdin.resume();
        stdin.on('data', onData);
    });
}

const required = value => value ? null : '這項必填';
const discordId = value => !value || /^\d{17,20}$/.test(value) ? null : '請貼上 Discord 的數字 ID';

const DISCORD_FIELDS = [
    { name: 'discordBotToken', label: 'Discord Bot Token', secret: true, validate: required },
    { name: 'discordApplicationID', label: 'Application ID', validate: value => required(value) || discordId(value) },
    { name: 'commandLogChannelID', label: '指令紀錄頻道 ID', validate: discordId },
];

// General betting settings live in normalMenu; extra games are configured in gamesMenu.
const BOT_FIELDS = [
    { name: 'username', label: '代號' },
    { name: 'host', label: '伺服器 IP', validate: required },
    { name: 'betRecordChannelID', label: '下注紀錄頻道 ID', validate: discordId },
    { name: 'consoleChannelID', label: 'Console 頻道 ID', validate: discordId },
    { name: 'warp', label: 'Warp 點 (玩家私訊 play 時回到這裡，例 jimmybet)' },
    ...(HAS_LICENSE ? [{ name: 'key', label: '授權金鑰 (所有玩法必填)', secret: true }] : []),
];

const show = (value, secret) => value === undefined || value === null || value === '' ? '(未設定)' : secret ? '(已設定)' : value;

// Enter = keep the current value, - = clear it
async function ask(rl, label, current = '', { validate, secret } = {}) {
    for (;;) {
        const hint = current ? ` [${secret ? '已設定，Enter 保留' : current}]` : '';
        const input = (await rl.question(`${label}${hint}: `)).trim();
        const value = input === '-' ? '' : input || current;
        const error = validate?.(value);
        if (!error) return value;
        console.log(`  ✗ ${error}`);
    }
}

function prompter() {
    const rl = readline.createInterface({ input: process.stdin, output: process.stdout });
    const lines = rl[Symbol.asyncIterator]();
    return {
        async question(text) {
            process.stdout.write(text);
            const { value, done } = await lines.next();
            if (done) throw new Error('輸入已結束，設定未完成');
            return value;
        },
        close: () => rl.close(),
    };
}

const BACK = Symbol('back');

async function menu(rl, title, build) {
    let notice = '';
    for (;;) {
        const items = build();
        console.clear();
        console.log(`========== ${title} ==========\n`);
        for (const item of items) console.log(` ${item.key}. ${item.label}`);
        if (notice) console.log(`\n${notice}`);
        const choice = (await rl.question('\n請輸入選項:')).trim().toLowerCase();
        const item = items.find(i => i.key === choice);
        const result = item ? await item.run() : '✗ 沒有這個選項';
        if (result === BACK) return;
        notice = result || '';
    }
}

const fieldItems = (rl, target, fields) => fields.map((field, i) => ({
    key: String(i + 1),
    label: `${field.label}: ${show(target[field.name], field.secret)}`,
    run: async () => { target[field.name] = await ask(rl, field.label, target[field.name], field); },
}));

function botFields(bots, bot) {
    const usernameValidate = value => !/^\w+$/.test(value) ? '只能用英文，數字和底線'
        : bots.some(other => other !== bot && String(other.username ?? '').toLowerCase() === value.toLowerCase()) ? '這個代號已經用過了' : null;
    return BOT_FIELDS.map(field => field.name === 'username' ? { ...field, validate: usernameValidate } : field);
}

const seconds = value => /^\d+$/.test(value) && Number(value) >= 1 ? null : '請輸入 1 以上的整數';

function autoMessagesMenu(rl, bot) {
    bot.autoMessages ??= [];
    const list = bot.autoMessages;
    const edit = async entry => {
        entry.message = await ask(rl, '宣傳詞 (輸入 - 刪除這則)', entry.message);
        if (!entry.message) {
            list.splice(list.indexOf(entry), 1);
            return '已刪除';
        }
        entry.waitSeconds = Number(await ask(rl, '每幾秒發一次', String(entry.waitSeconds), { validate: seconds }));
    };
    return menu(rl, `${bot.username} 的自動宣傳`, () => [
        ...list.map((entry, i) => ({ key: String(i + 1), label: `[每 ${entry.waitSeconds} 秒] ${entry.message}`, run: () => edit(entry) })),
        {
            key: 'a', label: '新增宣傳詞', run: async () => {
                const entry = { message: '', waitSeconds: 60 };
                list.push(entry);
                return await edit(entry) && '已取消';
            },
        },
        { key: '0', label: '返回', run: () => BACK },
    ]);
}

// Paid games' odds and announcements; the game list is what the bot stored at its last successful license check
function gamesMenu(rl, bot) {
    const catalog = Object.entries(readCatalog(bot));
    if (!catalog.length) return '無已載入的額外玩法。一般對賭不需下載，請選 b 設定; 金鑰含額外玩法時，先啟動並載入成功後再設定';
    return menu(rl, `${bot.username} 的付費玩法`, () => [
        ...catalog.map(([id, game], i) => ({ key: String(i + 1), label: game.name, run: () => gameMenu(rl, bot, id, game) })),
        { key: '0', label: '返回', run: () => BACK },
    ]);
}

function normalMenu(rl, bot) {
    const fields = [
        ['eodds', '綠寶石賠率'], ['codds', '村民錠賠率'],
        ['emin', '綠寶石下注下限'], ['emax', '綠寶石下注上限'],
        ['cmin', '村民錠下注下限'], ['cmax', '村民錠下注上限'],
    ];
    return menu(rl, `${bot.username} 的一般對賭`, () => [
        ...fields.map(([name, label], i) => ({
            key: String(i + 1), label: `${label}: ${bot[name] ?? BET_DEFAULTS[name]}`,
            run: async () => {
                const validate = text => {
                    const value = Number(text);
                    if (!text || !Number.isFinite(value) || value < 0) return '請輸入 0 以上的數字';
                    if (name.endsWith('odds')) return null;
                    if (!Number.isSafeInteger(value) || value < 1) return '下注金額請輸入 1 以上的整數';
                    const other = name[0] + (name.endsWith('min') ? 'max' : 'min');
                    const limit = Number(bot[other] ?? BET_DEFAULTS[other]);
                    return (name.endsWith('min') ? value > limit : value < limit) ? '下注下限不得大於上限，請先調整另一端' : null;
                };
                bot[name] = Number(await ask(rl, label, String(bot[name] ?? BET_DEFAULTS[name]), { validate }));
            },
        })),
        { key: '0', label: '返回', run: () => BACK },
    ]);
}

function gameMenu(rl, bot, id, { name, settings }) {
    return menu(rl, `${bot.username} 的${name}`, () => [
        ...fieldsOf(settings).map((field, i) => ({
            key: String(i + 1),
            label: `${field.label}: ${currentValue(bot[id], field)}`,
            run: async () => {
                if (typeof field.default === 'string' && settings.vars) console.log(`可以用的變數: ${settings.vars}`);
                const current = String(currentValue(bot[id], field));
                const input = await ask(rl, `${field.label} (輸入 - 回到預設)`, current, { validate: value => value && parseValue(field, value).error });
                if (input !== current) setField(bot, id, settings, field, input ? parseValue(field, input).value : undefined);
            },
        })),
        { key: '0', label: '返回', run: () => BACK },
    ]);
}

function botMenu(rl, bots, bot) {
    return menu(rl, `機器人 ${bot.username}`, () => [
        ...fieldItems(rl, bot, botFields(bots, bot)),
        { key: 'b', label: HAS_LICENSE ? '一般對賭 (賠率，下注上下限; 不需下載)' : '對賭設定 (賠率，下注上下限)', run: () => normalMenu(rl, bot) },
        { key: 'm', label: `自動宣傳: ${bot.autoMessages?.length ? `${bot.autoMessages.length} 則` : '(未設定)'}`, run: () => autoMessagesMenu(rl, bot) },
        ...(HAS_LICENSE ? [{ key: 'g', label: Object.keys(readCatalog(bot)).length ? '額外玩法設定 (上次載入的快取，非即時授權)' : '額外玩法: 無已載入項目 (一般對賭請選 b)', run: () => gamesMenu(rl, bot) }] : []),
        {
            key: 'd', label: '刪除這隻機器人', run: async () => {
                if ((await rl.question(`確定要刪除 ${bot.username}? 輸入 y 確認:`)).trim().toLowerCase() !== 'y') return '已取消';
                bots.splice(bots.indexOf(bot), 1);
                return BACK;
            },
        },
        { key: '0', label: '返回', run: () => BACK },
    ]);
}

function botsMenu(rl, bots) {
    return menu(rl, '機器人', () => [
        ...bots.map((bot, i) => ({ key: String(i + 1), label: `${bot.username} (${bot.host})`, run: () => botMenu(rl, bots, bot) })),
        {
            key: 'a', label: '新增機器人', run: async () => {
                console.log('代號是用來區分機器人，存下注紀錄和錢包的，設定後請不要再改');
                const bot = { username: '', host: 'mcfallout.net', betRecordChannelID: '', consoleChannelID: '', ...(HAS_LICENSE ? { key: '' } : {}) };
                bot.username = await ask(rl, '機器人代號 (英文，數字，底線)', '', botFields(bots, bot)[0]);
                bots.push(bot);
                return botMenu(rl, bots, bot);
            },
        },
        { key: '0', label: '返回', run: () => BACK },
    ]);
}

function keysMenu(rl, bots) {
    return menu(rl, '授權金鑰', () => [
        ...bots.map((bot, i) => ({
            key: String(i + 1), label: `${bot.username}: ${show(bot.key, true)}`,
            run: async () => { bot.key = await ask(rl, `${bot.username} 的授權金鑰`, bot.key, { secret: true }); },
        })),
        { key: '0', label: '儲存並啟動', run: () => BACK },
    ]);
}

// First-run setup: a bot without a key is pointed to Discord to apply for one; it can still start without a key, but every game stops accepting bets
async function offerKeys(rl, config) {
    if (!HAS_LICENSE) return;
    const keyless = config.bots.filter(bot => !bot.key);
    if (!keyless.length) return;
    console.log(`
${keyless.map(bot => bot.username).join('，')} 沒有設定授權金鑰，所有玩法皆無法下注`);
    console.log(`請到 Discord 伺服器申請金鑰: ${DISCORD_INVITE}`);
    const answer = (await rl.question('已經有金鑰了嗎? 輸入 y 前往金鑰設定，直接按 Enter 暫不開放下注:')).trim().toLowerCase();
    if (answer !== 'y') return;
    await keysMenu(rl, config.bots);
    writeConfig(config);
}

function missing(config) {
    return [
        !config.general.admins.length && '管理員',
        !config.discord.discordBotToken && 'Discord Bot Token',
        !config.discord.discordApplicationID && 'Application ID',
        !config.bots.length && '至少一隻機器人',
    ].filter(Boolean);
}

async function wizard(original, { firstRun = false } = {}) {
    const config = structuredClone(original);
    config.general = { ...config.general, admins: config.general?.admins ?? [] };
    config.discord = { discordBotToken: '', discordApplicationID: '', commandLogChannelID: '', ...config.discord };
    config.bots ??= [];

    const rl = prompter();
    try {
        await menu(rl, '廢土對賭機器人 設定', () => [
            {
                key: '1', label: `管理員: ${show(config.general.admins.join(', '))}`, run: async () => {
                    const text = await ask(rl, '管理員的 Minecraft ID (多個用逗號分隔)', config.general.admins.join(', '));
                    config.general.admins = text.split(/[,\s]+/).filter(Boolean);
                },
            },
            ...fieldItems(rl, config.discord, DISCORD_FIELDS).map((item, i) => ({ ...item, key: String(i + 2) })),
            { key: '5', label: `機器人: ${show(config.bots.map(bot => bot.username).join(', '))}`, run: () => botsMenu(rl, config.bots) },
            {
                key: '0', label: '儲存並啟動', run: async () => {
                    const lacking = missing(config);
                    if (lacking.length) return `✗ 還沒設定: ${lacking.join('，')}`;
                    writeConfig(config);
                    if (firstRun) await offerKeys(rl, config);
                    return BACK;
                },
            },
        ]);
        console.log('\n設定已儲存，正在啟動...\n');
    } finally {
        rl.close();
    }
}

async function runSetup(logger, { openWizard = wizard, waitForKey = waitAnyKey } = {}) {
    let config = {};
    try {
        if (fs.existsSync(CONFIG_PATH)) config = readConfig();
    } catch (error) {
        if (fs.existsSync(CONFIG_PATH)) logger.error(error.message);
    }

    try {
        const legacy = legacySetup(config);
        if (legacy) {
            logger.warn(`偵測到舊版設定 ${legacy.source}，已匯入舊值，請確認管理員，賠率與其他設定後按 "儲存並啟動"; 原始檔案會保留`);
            return openWizard(legacy.config);
        }
    } catch (error) {
        logger.error(`舊版設定讀取失敗: ${error.message}`);
        return openWizard(config);
    }

    if (!isConfigured(config)) {
        logger.warn('尚未完成設定，進入設定頁面');
        return openWizard(config, { firstRun: true });
    }

    logger.log('5 秒內按任意鍵進入設定頁面');
    if (await waitForKey(5000)) await openWizard(config);
}

module.exports = { runSetup, offerKeys };
