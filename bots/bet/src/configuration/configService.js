const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const toml = require('smol-toml');
const Logger = require('../logging/logger');
const { normalizeBotKey } = require('../messages/format');

const logger = new Logger('Config');
const CONFIG_PATH = path.join(process.cwd(), 'config.toml');

let lastGood = null;
let lastError = '';
let lastBrokenRaw = null;

function parseTomlFile(filePath) {
    return toml.parse(fs.readFileSync(filePath, 'utf-8').replace(/^\uFEFF/, ''));
}

function parses(filePath) {
    try {
        parseTomlFile(filePath);
        return true;
    } catch {
        return false;
    }
}

// Keep a copy of an unreadable config before setup or a later save can replace it
function preserveBrokenConfig() {
    try {
        const raw = fs.readFileSync(CONFIG_PATH, 'utf-8');
        if (raw === lastBrokenRaw) return null;
        lastBrokenRaw = raw;
        const backup = `${CONFIG_PATH}.broken-${Date.now()}`;
        fs.copyFileSync(CONFIG_PATH, backup);
        return backup;
    } catch {
        return null;
    }
}

function readConfig() {
    try {
        lastGood = parseTomlFile(CONFIG_PATH);
        lastError = '';
        lastBrokenRaw = null;
    } catch (error) {
        const message = `config.toml 讀取失敗，請檢查格式 (${error.message})`;
        if (!lastGood) {
            if (error?.code !== 'ENOENT' && fs.existsSync(CONFIG_PATH)) {
                const broken = preserveBrokenConfig();
                if (broken) logger.warn(`已備份損毀的設定檔到 ${path.basename(broken)}`);
                const bakPath = `${CONFIG_PATH}.bak`;
                if (fs.existsSync(bakPath)) {
                    try {
                        lastGood = parseTomlFile(bakPath);
                        logger.warn(`${message}，先沿用 config.toml.bak`);
                        return structuredClone(lastGood);
                    } catch { /* backup also unreadable */ }
                }
            }
            throw new Error(message);
        }
        if (message !== lastError) logger.error(`${message}，先沿用上一次的設定`);
        lastError = message;
    }
    return structuredClone(lastGood);
}

function writeConfig(config) {
    const text = toml.stringify(config);
    toml.parse(text);

    // .bak is the last config that parsed: a broken config.toml must not replace it, so that one is kept as .broken-<ms> instead
    if (fs.existsSync(CONFIG_PATH)) {
        if (parses(CONFIG_PATH)) fs.copyFileSync(CONFIG_PATH, `${CONFIG_PATH}.bak`);
        else preserveBrokenConfig();
    }
    const tempPath = `${CONFIG_PATH}.${process.pid}.${crypto.randomUUID()}.tmp`;
    try {
        fs.writeFileSync(tempPath, text, 'utf-8');
        fs.renameSync(tempPath, CONFIG_PATH);
    } finally {
        fs.rmSync(tempPath, { force: true });
    }
    lastGood = structuredClone(config);
    lastBrokenRaw = null;
}

const botKeyOf = botConfig => normalizeBotKey(botConfig?.username);

const findBot = (bots, name) => (bots || []).find(bot => botKeyOf(bot) === normalizeBotKey(name)) || null;

function readBotConfig(botKey) {
    return findBot(readConfig().bots, botKey);
}

module.exports = { readConfig, readBotConfig, writeConfig, botKeyOf, findBot, CONFIG_PATH };
