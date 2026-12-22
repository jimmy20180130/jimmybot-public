const schema = `
CREATE TABLE IF NOT EXISTS ranks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    displayName TEXT NOT NULL,
    discordid TEXT DEFAULT '',
    daily TEXT DEFAULT '{}',
    bonusodds REAL DEFAULT 0,
    bot TEXT NOT NULL,
    createdAt DATETIME DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS users (
    playeruuid TEXT PRIMARY KEY, 
    playerid TEXT,
    discordid TEXT,
    createdAt DATETIME DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS playerStats (
    playeruuid TEXT NOT NULL,
    bot TEXT NOT NULL,
    rankId INTEGER,
    emerald REAL DEFAULT 0,
    coin REAL DEFAULT 0,
    PRIMARY KEY (playeruuid, bot),
    FOREIGN KEY (playeruuid) REFERENCES users(playeruuid) ON DELETE CASCADE,
    FOREIGN KEY (rankId) REFERENCES ranks(id) ON DELETE SET NULL
);

CREATE TABLE IF NOT EXISTS signInRecords (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    playeruuid TEXT NOT NULL,
    bot TEXT NOT NULL,
    rewardAmount TEXT NOT NULL,
    createdAt DATETIME DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (playeruuid) REFERENCES users(playeruuid) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS betRecords (
    betuuid TEXT PRIMARY KEY,
    playeruuid TEXT NOT NULL,
    bot TEXT NOT NULL,
    playerid TEXT,
    currency TEXT,
    amount REAL,
    result TEXT,
    odds REAL,
    bonusodds REAL,
    game TEXT,
    createdAt DATETIME DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (playeruuid) REFERENCES users(playeruuid) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS recordTemplates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ownerDiscordId TEXT NOT NULL,
    name TEXT NOT NULL COLLATE NOCASE,
    filters TEXT NOT NULL,
    createdAt DATETIME DEFAULT CURRENT_TIMESTAMP,
    UNIQUE(ownerDiscordId, name)
);

CREATE INDEX IF NOT EXISTS idx_users_discordid ON users(discordid);
CREATE INDEX IF NOT EXISTS idx_users_playerid ON users(playerid COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS idx_betRecords_player ON betRecords(playeruuid, bot, createdAt);
CREATE INDEX IF NOT EXISTS idx_betRecords_bot ON betRecords(bot, createdAt);
CREATE INDEX IF NOT EXISTS idx_signInRecords_player ON signInRecords(playeruuid, bot);
`;

function applySchema(db) {
    db.run(schema);

    for (const [table, column, type] of [['playerStats', 'bonusodds', 'REAL'], ['playerStats', 'daily', 'TEXT'], ['betRecords', 'game', 'TEXT']]) {
        const exists = db.query(`PRAGMA table_info(${table})`).all().some(col => col.name === column);
        if (!exists) db.run(`ALTER TABLE ${table} ADD COLUMN ${column} ${type}`);
    }
}

module.exports = { applySchema };
