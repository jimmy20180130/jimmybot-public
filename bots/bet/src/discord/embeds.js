const { EmbedBuilder } = require('discord.js');
const { t } = require('../messages/i18n');
const { money, escapeDiscordId, CURRENCY_LABEL } = require('../messages/format');

const FOOTER = {
    text: 'Jimmy Bot',
    iconURL: 'https://cdn.discordapp.com/icons/1173075041030787233/bbf79773eab98fb335edc9282241f9fe.webp?size=1024',
};

const base = color => new EmbedBuilder().setColor(color).setFooter(FOOTER).setTimestamp();

/** @param {{ player, currency, amount, returnAmount, odds, bonusOdds, outcome }} result BetService result */
function betRecordEmbed(result) {
    const currencyIcon = result.currency === 'emerald' ? '💵' : '💴';
    const playerId = escapeDiscordId(result.player);
    const vars = {
        currency: CURRENCY_LABEL[result.currency],
        amount: money(result.amount),
        returnAmount: money(result.returnAmount),
        odds: (result.odds + result.bonusOdds).toFixed(2),
    };

    const embed = result.outcome === 'win'
        ? base('#00ff1e')
            .setTitle(t('core.dcBot.betWinTitle', { currencyIcon, playerId }))
            .setDescription(t('core.dcBot.betWinDescription', vars))
        : base('#ff0000')
            .setTitle(t('core.dcBot.betLoseTitle', { currencyIcon, playerId }))
            .setDescription(t('core.dcBot.betLoseDescription', vars));
    if (['wallet', 'uncertain', 'failed'].includes(result.paymentStatus)) {
        embed.addFields({ name: '付款狀態', value: t(`service.payment.status.${result.paymentStatus}`) });
    }
    return embed;
}

function commandLogEmbed(source, player, command, args) {
    const descKey = source === 'discord' ? 'core.dcBot.commandLogDcDescription' : 'core.dcBot.commandLogMcDescription';
    return base('#5865F2')
        .setTitle(t('core.dcBot.commandLogTitle', { player: escapeDiscordId(player) }))
        .setDescription(t(descKey, { player: escapeDiscordId(player), command, args: args || '' }).trim());
}

module.exports = { betRecordEmbed, commandLogEmbed };
