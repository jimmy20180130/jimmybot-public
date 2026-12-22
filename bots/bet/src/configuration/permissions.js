// Permission has one rule:
//   admin = a Minecraft ID in config.toml [general] admins
//   on Discord only the whitelist counts; the server's Administrator permission does not
const User = require('../models/user');
const { readConfig } = require('./configService');

// An old config without admins falls back to the old general.whitelist + each bot's whitelist
function getAdmins(config = readConfig()) {
    return config.general?.admins
        ?? [...(config.general?.whitelist || []), ...(config.bots || []).flatMap(bot => bot.whitelist || [])];
}

function isAdmin(playerName) {
    if (!playerName) return false;
    const name = String(playerName).toLowerCase();
    return getAdmins().some(admin => String(admin).toLowerCase() === name);
}

function isDiscordAdmin(interaction) {
    return isAdmin(User.getByDiscordId(interaction.user.id)?.playerid);
}

module.exports = { getAdmins, isAdmin, isDiscordAdmin };
