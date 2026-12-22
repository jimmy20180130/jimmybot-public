const { resolveUser } = require('../../accountLinking/linkService');
const PlayerStats = require('../../models/playerStats');
const MinecraftDataService = require('../../accountLinking/minecraftDataService');
const { isAdmin } = require('../../configuration/permissions');
const { t } = require('../../messages/i18n');

/**
 * Command module format:
 *   name, aliases?, description, requireAdmin?
 *   execute(ctx, { sender, command, args, playeruuid, user })
 */
const COMMANDS = [
    require('./cpay'),
    require('./deposit'),
    require('./epay'),
    require('./link'),
    require('./money'),
    require('./play'),
    require('./restart'),
    require('./signIn'),
    require('./stop'),
    require('./wallet'),
    ...require('./extraCommands'),
];

const byName = new Map(COMMANDS.flatMap(cmd => [cmd.name, ...(cmd.aliases || [])].map(name => [name, cmd])));

async function executeCommand(ctx, sender, command, args) {
    const cmd = byName.get(command);
    if (!cmd) return;

    ctx.emit('command', { sender, command, args });
    const senderKey = sender.toLowerCase();
    if (senderKey === ctx.key || senderKey === ctx.bot?.username?.toLowerCase()) return;

    try {
        const playeruuid = await MinecraftDataService.resolveUuid(sender, ctx.bot);
        const user = playeruuid ? await resolveUser(ctx, playeruuid, sender) : null;

        if (!user) {
            ctx.say(t('mc.command.unexpectedError', { sender }));
            ctx.logger.error(`無法解析玩家 UUID 或建立使用者資料: ${sender}`);
            return;
        }

        PlayerStats.get(playeruuid, ctx.key);

        if (cmd.requireAdmin && !isAdmin(sender)) return;

        await cmd.execute(ctx, { sender, command, args, playeruuid, user });
    } catch (err) {
        ctx.logger.error(`執行指令 ${command} 時發生錯誤: ${err?.stack || err}`);
        ctx.say(t('mc.command.internalError', { sender, command }));
    }
}

module.exports = { executeCommand };
