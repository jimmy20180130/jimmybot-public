const db = require('../database/index');
const { normalizeUuid } = require('../messages/format');

class User {
    // With or without dashes, any letter case
    static getByUuid(uuid) {
        return db.query(`
            SELECT * FROM users WHERE playeruuid = ?
        `).get(normalizeUuid(uuid));
    }

    // Minecraft names are case-insensitive
    static getByPlayerId(playerid) {
        return db.query(`
            SELECT * FROM users WHERE playerid = ? COLLATE NOCASE
        `).get(String(playerid || '').trim());
    }

    static getByDiscordId(discordId) {
        return db.query(`
            SELECT * FROM users WHERE discordid = ?
        `).get(discordId);
    }

    static searchPlayers(keyword, limit = 20) {
        return db.query(`
            SELECT playerid, playeruuid FROM users 
            WHERE playerid LIKE ? OR playeruuid = ?
            LIMIT ?
        `).all(`%${keyword}%`, keyword, limit);
    }

    static create({ playeruuid, playerid, discordid = null }) {
        const normalizedUuid = normalizeUuid(playeruuid);
        if (!normalizedUuid) {
            return null;
        }

        const normalizedPlayerId = String(playerid || '').trim();
        const normalizedDiscordId = typeof discordid === 'string' ? discordid.trim() : null;

        const stmt = db.query(`
            INSERT INTO users (playeruuid, playerid, discordid)
            VALUES (?, ?, ?)
            ON CONFLICT(playeruuid) DO UPDATE SET
                playerid = CASE
                    WHEN excluded.playerid IS NOT NULL AND excluded.playerid != '' THEN excluded.playerid
                    ELSE users.playerid
                END,
                discordid = CASE
                    WHEN excluded.discordid IS NOT NULL THEN excluded.discordid
                    ELSE users.discordid
                END
        `);
        return stmt.run(normalizedUuid, normalizedPlayerId || null, normalizedDiscordId);
    }

    static linkDiscord(playeruuid, discordid) {
        const normalizedUuid = normalizeUuid(playeruuid);
        if (!normalizedUuid) return { changes: 0 };
        const stmt = db.query(`
            UPDATE users SET discordid = ? WHERE playeruuid = ?
        `);
        return stmt.run(discordid, normalizedUuid);
    }
}

module.exports = User;