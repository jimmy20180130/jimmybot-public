const User = require('../models/user');
const { normalizeUuid } = require('../messages/format');
const Logger = require('../logging/logger');

const logger = new Logger('MinecraftData');
const CACHE_MS = 10 * 60 * 1000;
const MAX_CACHE = 5000;
const cache = new Map(); // Lower-case name or uuid → { profile, expires }

async function fetchJson(url) {
    try {
        // A timeout is required: bets wait on this inside the lock, so a stuck API would block the whole queue
        const res = await fetch(url, { signal: AbortSignal.timeout(5000) });
        return res.ok ? await res.json() : null;
    } catch (err) {
        logger.warn(`查詢失敗 ${url}: ${err.message}`);
        return null;
    }
}

/**
 * Look up a player by name or UUID, asking Mojang → PlayerDB in turn.
 * @returns {Promise<{ uuid: string, name: string } | null>}
 */
async function lookup(query) {
    const trimmed = String(query ?? '').trim();
    const uuid = normalizeUuid(trimmed);
    if (!uuid && !/^\w{1,16}$/.test(trimmed)) return null;

    const key = uuid || trimmed.toLowerCase();
    const hit = cache.get(key);
    if (hit && hit.expires > Date.now()) return hit.profile;

    const mojang = uuid
        ? [`https://api.minecraftservices.com/minecraft/profile/lookup/${uuid}`]
        : [`https://api.mojang.com/users/profiles/minecraft/${key}`, `https://api.minecraftservices.com/minecraft/profile/lookup/name/${key}`];

    let profile = null;
    for (const url of mojang) {
        const data = await fetchJson(url);
        if (data?.id && data?.name) { profile = { uuid: normalizeUuid(data.id), name: data.name }; break; }
    }
    if (!profile) {
        const player = (await fetchJson(`https://playerdb.co/api/player/minecraft/${key}`))?.data?.player;
        if (player) profile = { uuid: normalizeUuid(player.raw_id), name: player.username };
    }
    if (!profile?.uuid || !profile.name) return null;

    for (const [k, v] of cache) if (v.expires <= Date.now()) cache.delete(k);
    while (cache.size >= MAX_CACHE) cache.delete(cache.keys().next().value);
    const entry = { profile, expires: Date.now() + CACHE_MS };
    cache.set(profile.uuid, entry);
    cache.set(profile.name.toLowerCase(), entry);
    return profile;
}

/**
 * In-game player name → UUID.
 * Players online on the same shard as the bot are read straight from the tab list (no API call), then Mojang, and only when the APIs are all down the database's remembered value.
 */
async function resolveUuid(name, bot) {
    return normalizeUuid(bot?.players?.[name]?.uuid)
        ?? (await lookup(name))?.uuid
        ?? User.getByPlayerId(name)?.playeruuid
        ?? null;
}

module.exports = { lookup, resolveUuid };
