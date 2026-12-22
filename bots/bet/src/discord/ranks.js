const Rank = require('../models/rank');
const { normalizeBotKey } = require('../messages/format');

const positive = value => {
    const amount = Number(value || 0);
    return Number.isFinite(amount) && amount > 0 ? amount : 0;
};

function memberRoleIds(client, discordId) {
    const roleIds = new Set();
    if (!discordId || !client?.isReady()) return roleIds;

    for (const guild of client.guilds.cache.values()) {
        for (const roleId of guild.members.cache.get(discordId)?.roles.cache.keys() ?? []) {
            roleIds.add(String(roleId));
        }
    }
    return roleIds;
}

/**
 * A player's rank effect on one bot: every matching rank is summed; with none (including unlinked) the unlinked rank applies
 * @returns {{ ranks: object[], bonusOdds: number, daily: { e: number, c: number } }}
 */
function rankPerks(client, discordId, botKey) {
    const key = normalizeBotKey(botKey);
    const roleIds = memberRoleIds(client, discordId);
    const matched = Rank.getByBot(key).filter(rank => rank.discordid && roleIds.has(String(rank.discordid)));
    const ranks = matched.length > 0 ? matched : [Rank.ensureDefaultForBot(key)];

    return {
        ranks,
        bonusOdds: ranks.reduce((sum, rank) => sum + Number(rank.bonusodds || 0), 0),
        daily: ranks.reduce((sum, rank) => ({ e: sum.e + positive(rank.daily?.e), c: sum.c + positive(rank.daily?.c) }), { e: 0, c: 0 }),
    };
}

async function loadMembers(client, logger) {
    for (const guild of client.guilds.cache.values()) {
        await guild.members.fetch().catch(err => logger.warn(`讀取伺服器成員失敗 (guild=${guild.id}):`, err?.message));
    }
}

module.exports = { rankPerks, loadMembers };
