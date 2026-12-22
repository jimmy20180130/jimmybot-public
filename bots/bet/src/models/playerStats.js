const db = require('../database/index');
const Rank = require('./rank');
const { normalizeBotKey } = require('../messages/format');

class PlayerStats {
    static get(playeruuid, bot) {
        const normalizedBot = normalizeBotKey(bot);
        // Bonus and sign-in reward are written to playerStats as the sum over all ranks; only when NULL does it fall back to the rank of rankId
        const stats = db.query(`
            SELECT ps.*, r.displayName as rankName, r.discordid,
                   COALESCE(ps.bonusodds, r.bonusodds) as bonusodds,
                   COALESCE(ps.daily, r.daily) as daily
            FROM playerStats ps
            LEFT JOIN ranks r ON ps.rankId = r.id
            WHERE ps.playeruuid = ? AND ps.bot = ?
        `).get(playeruuid, normalizedBot);

        if (!stats) {
            const defaultRank = Rank.ensureDefaultForBot(normalizedBot);
            db.query(`
                INSERT INTO playerStats (playeruuid, bot, rankId, emerald, coin)
                VALUES (?, ?, ?, 0, 0)
            `).run(playeruuid, normalizedBot, defaultRank.id);

            return this.get(playeruuid, normalizedBot);
        }

        return stats;
    }

    // Create the row first when missing, or an admin adding money to someone who never played on this bot could not add it
    static updateWallet(playeruuid, bot, { eChange = 0, cChange = 0 }) {
        this.get(playeruuid, bot);
        return db.query(`
            UPDATE playerStats
            SET emerald = emerald + ?, coin = coin + ?
            WHERE playeruuid = ? AND bot = ?
        `).run(eChange, cChange, playeruuid, normalizeBotKey(bot));
    }
}

module.exports = PlayerStats;