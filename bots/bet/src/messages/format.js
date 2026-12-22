const Decimal = require('decimal.js');

function money(n) {
    const num = Number(n);
    return Number.isFinite(num) ? num.toLocaleString('en-US') : String(n);
}

// Discord treats _ as italics
const escapeDiscordId = id => String(id).replace(/_/g, '\\_');

const CURRENCY_LABEL = { emerald: '綠寶石', coin: '村民錠' };

// Strip -, lower-case; null when not a valid UUID
function normalizeUuid(value) {
    if (typeof value !== 'string') return null;
    const uuid = value.trim().replace(/-/g, '').toLowerCase();
    return /^[0-9a-f]{32}$/.test(uuid) ? uuid : null;
}

// Bot key = the config username lower-cased; the bot column in the DB stores this
const normalizeBotKey = name => String(name || '').trim().toLowerCase();

// Bet amount × odds, rounded down (Decimal avoids 100 * 1.15 = 114.99999)
const payoutOf = (amount, odds) => new Decimal(amount).times(odds || 0).floor().toNumber();

const clock = () => new Date().toLocaleTimeString('zh-TW', { hour12: false });

module.exports = { money, escapeDiscordId, CURRENCY_LABEL, normalizeUuid, normalizeBotKey, payoutOf, clock };
