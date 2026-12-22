const crypto = require('node:crypto');
const codes = []; // { code, playeruuid, expiresAt }
const checked = new Map(); // playeruuid / discordId → time of the last check
const RECHECK_MS = 60 * 1000;
const MAX_CODES = 99999;
const MAX_CHECKED = 5000;

// A person the central server confirmed as linked, or could not be reached for, is not asked again within RECHECK_MS (bets / commands need not wait for the central server every time)
// Not remembered when the central server says unlinked: a player who just linked on the web has the link take effect on the next command / bet
const recent = id => RECHECK_MS > Date.now() - (checked.get(id) ?? -Infinity);
function remember(id, central) {
    if (central && !central.discordId && !central.playeruuid) return;
    const now = Date.now();
    if (checked.size >= 500) {
        for (const [key, at] of checked) if (now - at >= RECHECK_MS) checked.delete(key);
    }
    while (checked.size >= MAX_CHECKED) checked.delete(checked.keys().next().value);
    checked.set(id, now);
}
const User = require('../models/user');
const { normalizeUuid } = require('../messages/format');
const { t } = require('../messages/i18n');

function createLinkCode(playeruuid) {
    for (let i = codes.length - 1; i >= 0; i--) if (codes[i].expiresAt <= Date.now()) codes.splice(i, 1);

    const user = User.getByUuid(playeruuid);
    if (user?.discordid) {
        return null;
    }

    // check if there's already a code for this playeruuid
    const existing = codes.find(c => c.playeruuid === playeruuid && c.expiresAt > Date.now());
    if (existing) {
        return existing.code;
    }

    if (codes.length >= MAX_CODES) return null;
    let code;
    do {
        code = crypto.randomInt(1, 100000); // 00001 ~ 99999
    } while (codes.some(c => c.code === code));
    codes.push({ code, playeruuid, expiresAt: Date.now() + 3600000 }); // 1 hour expiration
    return code;
}

function verifyLinkCode(code) {
    const index = codes.findIndex(c => c.code === code && c.expiresAt > Date.now());
    if (index !== -1) {
        const playeruuid = codes[index].playeruuid;
        codes.splice(index, 1); // remove used code
        return playeruuid;
    }
    return null;
}

function applyCentralLink({ playeruuid, playerid, discordId }) {
    User.create({ playeruuid, playerid });
    User.linkDiscord(playeruuid, discordId);
    return User.getByUuid(playeruuid);
}

// Write the central link locally and upload it; if this Discord account was linked to someone else locally, clear that first
function saveLink(ctx, link) {
    const other = User.getByDiscordId(link.discordId);
    if (other && other.playeruuid !== normalizeUuid(link.playeruuid)) dropLink(ctx, other);
    const user = applyCentralLink(link);
    ctx.emit('sync', 'link', user);
    return user;
}

// The central server says unlinked: the local link (made with a verification code) does not count; clear it and upload, and the player must link again at the central server
function dropLink(ctx, user) {
    User.linkDiscord(user.playeruuid, null);
    const dropped = User.getByUuid(user.playeruuid);
    ctx.emit('sync', 'link', dropped);
    return dropped;
}

// Create / update the local player, then check the central link by uuid (the central server wins); when it is unreachable (null), keep the local one. Returns the local row (null for an invalid uuid)
// ctx = { centralLink(query), emit('sync', type, data), say? }
async function resolveUser(ctx, playeruuid, playerid) {
    User.create({ playeruuid, playerid });
    const user = User.getByUuid(playeruuid);
    if (!user || recent(user.playeruuid)) return user;
    let central = null;
    try { central = await ctx.centralLink?.({ playeruuid: user.playeruuid, playerid }) ?? null; }
    catch { central = null; }
    remember(user.playeruuid, central);
    if (!central) return user;
    if (central.discordId) {
        return central.discordId === user.discordid ? user : saveLink(ctx, { playeruuid: user.playeruuid, playerid, discordId: central.discordId });
    }
    if (!user.discordid) return user;
    ctx.say?.(t('mc.link.relink', { sender: playerid, url: central.url }));
    return dropLink(ctx, user);
}

// Discord side: check the central link by Discord ID (the central server wins), keep the local one when unreachable. Returns the local row or null
async function resolveDiscordUser(ctx, discordId) {
    const user = User.getByDiscordId(discordId);
    if (recent(discordId)) return user;
    let central = null;
    try { central = await ctx.centralLink?.({ discordId }) ?? null; }
    catch { central = null; }
    remember(discordId, central);
    if (!central) return user;
    if (central.playeruuid) {
        if (user?.playeruuid === normalizeUuid(central.playeruuid)) return user;
        if (user) dropLink(ctx, user);
        return saveLink(ctx, central);
    }
    if (user) dropLink(ctx, user);
    return null;
}

module.exports = {
    createLinkCode,
    verifyLinkCode,
    saveLink,
    resolveUser,
    resolveDiscordUser
};