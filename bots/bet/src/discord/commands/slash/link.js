const { SlashCommandBuilder, MessageFlags } = require('discord.js');
const { t } = require('../../../messages/i18n');
const { escapeDiscordId } = require('../../../messages/format');
const { verifyLinkCode } = require('../../../accountLinking/linkService');
const User = require('../../../models/user');

module.exports = {
    data: new SlashCommandBuilder()
        .setName('link')
        .setNameLocalizations({
            'zh-TW': '綁定'
        })
        .setDescription('Link your Minecraft account')
        .setDescriptionLocalizations({
            'zh-TW': '綁定你的 Minecraft 帳號'
        })
        .addIntegerOption(option =>
            option.setName('code')
                .setNameLocalizations({
                    'zh-TW': '驗證碼'
                })
                .setDescription('The verification code from the bot')
                .setDescriptionLocalizations({
                    'zh-TW': '從機器人取得的驗證碼'
                })
                .setRequired(true)
                .setMinValue(1)
                .setMaxValue(99999)
        ),

    async execute(interaction) {
        await interaction.deferReply({ flags: [MessageFlags.Ephemeral] });

        if (User.getByDiscordId(interaction.user.id)) {
            await interaction.editReply({ content: t('dc.link.alreadyLinked') });
            return;
        }

        const code = interaction.options.getInteger('code');
        const playeruuid = verifyLinkCode(code);

        if (!playeruuid) {
            await interaction.editReply({ content: t('dc.link.invalidCode') });
            return;
        }

        // The code comes from the player running link in game, which already created the row, so no API lookup is needed
        const player = User.getByUuid(playeruuid);
        if (!player) {
            await interaction.editReply({ content: t('dc.link.linkFailed') });
            return;
        }
        if (player.discordid) {
            await interaction.editReply({ content: t('dc.link.alreadyLinked') });
            return;
        }

        User.linkDiscord(playeruuid, interaction.user.id);
        interaction.client.emit('mcfSync', null, 'link', User.getByUuid(playeruuid)); // Every bot that has a key needs to know
        await interaction.editReply({ content: t('dc.link.success', { playerId: escapeDiscordId(player.playerid), playerUuid: playeruuid }) });
    },
};
