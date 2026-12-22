/**
 * Adjustable settings of paid games (odds, announcement messages...), used by the startup setup page and by the Discord /設定 command.
 *
 * A game module exports its own settings, shaped like [bots.<game id>] in config.toml:
 *   settings = {
 *     defaults: { odds: { win: 1.95 }, messages: { win: '&a{player} 中獎' } },
 *     labels: { 'odds.win': '贏的賠率', 'messages.win': '中獎公告' },
 *     vars: '{player} 玩家，{payout} 派彩...',   // variables usable in announcement messages
 *   }
 * Paid games are downloaded only after the license check, so every load saves a copy to data/games.json and the settings work even before the bot is online.
 */
const fs = require('node:fs');
const path = require('node:path');
const { createHash, randomUUID } = require('node:crypto');
const { botKeyOf } = require('../../configuration/configService');

const CATALOG_PATH = path.join(process.cwd(), 'data', 'games.json');
const UNSAFE_KEYS = new Set(['__proto__', 'constructor', 'prototype']);

/** @returns {Object.<string, { name: string, settings: object }>} game id → name and settings description */
function loadDocument() {
    try {
        const doc = JSON.parse(fs.readFileSync(CATALOG_PATH, 'utf-8'));
        return doc && typeof doc === 'object' && !Array.isArray(doc) ? doc : {};
    } catch {
        return {};
    }
}

const keyHash = bot => createHash('sha256').update(String(bot?.key ?? '')).digest('hex');

// The cache is not a license credential. The old format has no bot / key mapping, so it is listed in the menu only after a license check has run again.
function readCatalog(bot) {
    const doc = loadDocument();
    const games = doc.version === 2 ? doc.games ?? {} : doc;
    if (bot === undefined) return games;
    const key = botKeyOf(bot);
    const entry = doc.version === 2 && doc.bots && Object.hasOwn(doc.bots, key) ? doc.bots[key] : null;
    if (!bot?.key || !entry || entry.keyHash !== keyHash(bot)) return {};
    return Object.fromEntries((entry.ids ?? []).filter(id => Object.hasOwn(games, id)).map(id => [id, games[id]]));
}

// Each bot may be licensed for different games: merge instead of overwriting
function saveCatalog(games, bot) {
    const doc = loadDocument();
    const catalog = doc.version === 2 ? doc.games ?? {} : { ...doc };
    for (const game of games) {
        if (game.settings?.defaults && !UNSAFE_KEYS.has(game.id)) {
            catalog[game.id] = { name: game.name, settings: game.settings };
        }
    }
    try {
        if (!fs.existsSync(path.dirname(CATALOG_PATH))) fs.mkdirSync(path.dirname(CATALOG_PATH), { recursive: true });
        const bots = doc.version === 2 ? doc.bots ?? {} : {};
        if (bot) bots[botKeyOf(bot)] = { keyHash: keyHash(bot), ids: games.filter(game => game.settings?.defaults).map(game => game.id) };
        const tempPath = `${CATALOG_PATH}.${process.pid}.${randomUUID()}.tmp`;
        try {
            fs.writeFileSync(tempPath, JSON.stringify({ version: 2, games: catalog, bots }, null, 2), 'utf-8');
            fs.renameSync(tempPath, CATALOG_PATH);
        } finally {
            fs.rmSync(tempPath, { force: true });
        }
    } catch { }
}

const getPath = (node, key) => key.split('.').reduce((n, part) => (
    n && typeof n === 'object' && !UNSAFE_KEYS.has(part) && Object.hasOwn(n, part) ? n[part] : undefined
), node);

/** Flatten defaults into single items: [{ key: 'odds.win', label, default }]; an array's keys are 'odds.0' */
function fieldsOf(settings) {
    const fields = [];
    const walk = (node, prefix) => {
        for (const [name, value] of Object.entries(node)) {
            if (UNSAFE_KEYS.has(name)) continue;
            const key = prefix ? `${prefix}.${name}` : name;
            if (value !== null && typeof value === 'object') walk(value, key);
            else fields.push({ key, label: settings.labels?.[key] ?? key, default: value });
        }
    };
    walk(settings.defaults ?? {}, '');
    return fields;
}

/** The effective value: the config file's value if set, otherwise the default */
const currentValue = (options, field) => getPath(options, field.key) ?? field.default;

/** User input text → { value } or { error }; odds-like values (default is a number) must be a number >= 0 */
function parseValue(field, input) {
    if (typeof field.default !== 'number') return { value: String(input) };
    const value = Number(input);
    return String(input).trim() && Number.isFinite(value) && value >= 0 ? { value } : { error: '請輸入 0 以上的數字' };
}

/**
 * Change one item under botConfig[gameId]; value undefined = back to the default.
 * A game uses an array (e.g. the flower game's odds) as a whole, so the first edit of a single cell copies the whole default array in first.
 */
function setField(botConfig, gameId, settings, field, value) {
    const parts = String(field.key).split('.');
    if (UNSAFE_KEYS.has(gameId) || parts.some(part => !part || UNSAFE_KEYS.has(part))) {
        throw new Error('不合法的設定路徑');
    }
    const last = parts.pop();
    if (!Object.hasOwn(botConfig, gameId) || typeof botConfig[gameId] !== 'object' || botConfig[gameId] === null) {
        botConfig[gameId] = {};
    }
    let node = botConfig[gameId];
    let defaults = settings.defaults;
    for (const part of parts) {
        defaults = defaults && Object.hasOwn(defaults, part) ? defaults[part] : undefined;
        if (!Object.hasOwn(node, part) || typeof node[part] !== 'object' || node[part] === null) {
            node[part] = structuredClone(Array.isArray(defaults) ? defaults : {});
        }
        node = node[part];
    }
    if (value !== undefined) node[last] = value;
    else if (Array.isArray(node)) node[last] = field.default;
    else delete node[last];
}

module.exports = { readCatalog, saveCatalog, fieldsOf, currentValue, parseValue, setField };
