const { botKeyOf } = require('../configuration/configService');

const DISCORD_MAX_CONTENT = 2000;
const AUTOCOMPLETE_MAX = 25;

function parseDate(dateStr) {
    if (!dateStr) return null;
    const d = new Date(dateStr);
    return Number.isNaN(d.getTime()) ? null : d.toISOString().replace('T', ' ').substring(0, 19);
}

function parseAmountRange(rangeStr) {
    if (!rangeStr) return { min: null, max: null };
    const match = String(rangeStr).match(/(\d+)<=x<=(\d+)/);
    if (match) return { min: Number.parseInt(match[1], 10), max: Number.parseInt(match[2], 10) };
    return { min: null, max: null };
}

function normalizeTemplateCurrencyFilters(values = {}) {
    return {
        startTime: parseDate(values.startTime || values.laterThan || null),
        endTime: parseDate(values.endTime || values.earlierThan || null),
        minAmount: values.minAmount ?? values.greaterThan ?? null,
        maxAmount: values.maxAmount ?? values.lessThan ?? null,
    };
}

function autocompleteBots(bots, query = '') {
    const needle = String(query || '').trim().toLowerCase();
    return (Array.isArray(bots) ? bots : [])
        .filter(bot => bot?.username && String(bot.username).toLowerCase().includes(needle))
        .slice(0, AUTOCOMPLETE_MAX)
        .map(bot => ({ name: String(bot.username).slice(0, 100), value: botKeyOf(bot) }));
}

function truncateDiscord(text, max = DISCORD_MAX_CONTENT) {
    const str = String(text ?? '');
    return str.length > max ? `${str.slice(0, max - 3)}...` : str;
}

module.exports = {
    parseDate,
    parseAmountRange,
    normalizeTemplateCurrencyFilters,
    autocompleteBots,
    truncateDiscord,
};
