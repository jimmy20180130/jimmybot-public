const fs = require('node:fs');
const { Database } = require('bun:sqlite');
const { applySchema } = require('./schema');

// Data migrated from the old version is reused as is: never rebuilt, never overwriting existing data.
if (!fs.existsSync('./data')) fs.mkdirSync('./data', { recursive: true });
const db = new Database('./data/database.db');

db.run('PRAGMA foreign_keys = ON;');

applySchema(db);

// Each bot's "unlinked" rank is created on first use (Rank.ensureDefaultForBot)
module.exports = db;
