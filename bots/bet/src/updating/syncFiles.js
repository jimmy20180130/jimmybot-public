// Public build: an update replaces only the exe, so the exe carries the messages and writes them next to itself, keeping the lines the user edited.
const fs = require('node:fs');
const path = require('node:path');
const Logger = require('../logging/logger');
const { mergeJson } = require('./mergeJson');
const { isDevMode } = require('./updater');
const shipped = require('../../locales/zh_TW.json');

const logger = new Logger('Files');

/** undefined when there is no such file; throws when it is not JSON, so a file with a typo is never overwritten */
const readJson = file => fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8')) : undefined;

function writeJson(file, value) {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    const temp = `${file}.tmp`;
    fs.writeFileSync(temp, `${JSON.stringify(value, null, '\t')}\n`);
    fs.renameSync(temp, file); // whole or not at all: a file cut off halfway would lose the user's edits
}

async function syncFiles(_manifest, { root = process.cwd(), exePath = process.execPath, official = shipped } = {}) {
    if (isDevMode(exePath)) return;
    const target = path.join(root, 'locales', 'zh_TW.json');
    const previous = path.join(root, 'data', 'officialMessages.json'); // what the last version shipped: tells an edited line from an old one
    try {
        const local = readJson(target), base = readJson(previous);
        if (local && Bun.deepEquals(base, official)) return;
        writeJson(target, mergeJson(official, local, base ?? official));
        writeJson(previous, official);
    } catch (err) { logger.warn(`更新 locales/zh_TW.json 失敗，沿用本機版本: ${err.message}`); }
}

module.exports = { syncFiles };
