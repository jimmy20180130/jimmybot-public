const { createLinkCode, saveLink } = require('../../accountLinking/linkService');
const { t } = require('../../messages/i18n');

async function execute(ctx, { sender, playeruuid, user }) {
    if (user.discordid) return ctx.say(t('mc.link.alreadyLinked', { sender }));
    const central = await ctx.centralLink?.({ playeruuid: user.playeruuid, playerid: sender });
    if (central?.discordId) {
        saveLink(ctx, { playeruuid: user.playeruuid, playerid: sender, discordId: central.discordId });
        return ctx.say(t('mc.link.linked', { sender }));
    }
    if (central?.url) return ctx.say(t('mc.link.url', { sender, url: central.url }));
    const code = createLinkCode(playeruuid);
    ctx.say(code ? t('mc.link.getCode', { sender, code }) : t('mc.link.alreadyLinked', { sender }));
}

module.exports = {
    name: 'link',
    description: '綁定 Discord 帳號',
    aliases: ['綁定'],
    execute
};
