const db = require('../database/index');
const { randomUUID } = require('node:crypto');
const { normalizeUuid } = require('../messages/format');

class BetRecord {
    // odds: the base odds id at that moment
    // bonusodds: the player's bonus id at that moment
    // game: game id; NULL for old records
    static create({ betuuid = null, playeruuid, bot, playerid = null, currency, amount, result, odds, bonusodds, game = null }) {
        const normalizedPlayerUuid = normalizeUuid(playeruuid);
        if (!normalizedPlayerUuid) {
            const err = new Error('Invalid playeruuid for bet record');
            err.code = 'INVALID_PLAYERUUID';
            throw err;
        }

        const normalizedBetUuid = normalizeUuid(betuuid || randomUUID());
        if (!normalizedBetUuid) {
            const err = new Error('Invalid betuuid for bet record');
            err.code = 'INVALID_BETUUID';
            throw err;
        }

        const normalizedPlayerId = String(playerid || '').trim();

        const stmt = db.query(`
        INSERT INTO betRecords (betuuid, playeruuid, bot, playerid, currency, amount, result, odds, bonusodds, game)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
    `);
        stmt.run(normalizedBetUuid, normalizedPlayerUuid, bot, normalizedPlayerId || null, currency, amount, result, odds, bonusodds, game);
        return normalizedBetUuid;
    }

    static get(betuuid) {
        return db.query('SELECT * FROM betRecords WHERE betuuid = ?').get(betuuid) || null;
    }

    static getStats(filters) {
        let sql = `
            SELECT 
                COUNT(*) as totalBets,
                SUM(amount) as totalBetAmount,
                SUM(CASE WHEN result > 0 THEN result ELSE 0 END) as winAmount
            FROM betRecords 
            WHERE 1=1
        `;
        const params = [];

        if (filters.playeruuid) {
            sql += ` AND playeruuid = ?`;
            params.push(filters.playeruuid);
        }
        if (filters.bot) {
            sql += ` AND bot = ?`;
            params.push(filters.bot);
        }
        if (filters.currency) {
            sql += ` AND currency = ?`;
            params.push(filters.currency);
        }
        if (filters.startTime) {
            sql += ` AND createdAt >= ?`;
            params.push(filters.startTime);
        }
        if (filters.endTime) {
            sql += ` AND createdAt <= ?`;
            params.push(filters.endTime);
        }
        if (filters.minAmount !== undefined && filters.minAmount !== null) {
            sql += ` AND amount >= ?`;
            params.push(filters.minAmount);
        }
        if (filters.maxAmount !== undefined && filters.maxAmount !== null) {
            sql += ` AND amount <= ?`;
            params.push(filters.maxAmount);
        }

        return db.query(sql).get(...params);
    }
}

module.exports = BetRecord;