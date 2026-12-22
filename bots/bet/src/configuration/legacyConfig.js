const fs = require('node:fs');
const path = require('node:path');
const toml = require('smol-toml');
const { CONFIG_PATH } = require('./configService');

const OLD_CONFIG_PATH = path.join(process.cwd(), 'config.old.toml');
const has = (obj, key) => Object.hasOwn(obj ?? {}, key);

function isLegacyConfig(config) {
    return has(config?.general, 'whitelist') || (config?.bots ?? []).some(bot => has(bot, 'whitelist'));
}

function convertLegacyConfig(original) {
    const config = structuredClone(original);
    config.general ??= {};
    config.bots ??= [];
    const admins = config.general.admins ?? [
        ...(config.general.whitelist ?? []), ...config.bots.flatMap(bot => bot.whitelist ?? []),
    ];
    const seen = new Set();
    config.general.admins = admins.filter(admin => {
        const key = String(admin).toLowerCase();
        if (seen.has(key)) return false;
        seen.add(key);
        return true;
    });
    delete config.general.whitelist;
    for (const bot of config.bots) {
        delete bot.whitelist;
        bot.key ??= '';
    }
    return config;
}

// When a new config.toml already exists, config.old.toml is not imported again; the old file is kept for checking.
function legacySetup(config) {
    if (fs.existsSync(CONFIG_PATH)) {
        return isLegacyConfig(config) ? { config: convertLegacyConfig(config), source: 'config.toml' } : null;
    }
    if (!fs.existsSync(OLD_CONFIG_PATH)) return null;
    const original = toml.parse(fs.readFileSync(OLD_CONFIG_PATH, 'utf8').replace(/^\uFEFF/, ''));
    return { config: convertLegacyConfig(original), source: 'config.old.toml' };
}

module.exports = { legacySetup };
