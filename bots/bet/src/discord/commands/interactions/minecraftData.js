const { ApplicationCommandType, ContextMenuCommandBuilder, MessageFlags } = require('discord.js');
const User = require('../../../models/user');
const { t } = require('../../../messages/i18n');
const { escapeDiscordId } = require('../../../messages/format');

module.exports = {
	data: new ContextMenuCommandBuilder()
		.setName('minecraftData')
		.setNameLocalizations({
			'zh-TW': '查詢 Minecraft 資料'
		})
		.setType(ApplicationCommandType.User),
        
	name: 'minecraftData',
    
	async execute(interaction) {
		const targetUser = interaction.targetUser;
		const userData = User.getByDiscordId(targetUser.id);

		if (!userData) {
			await interaction.reply({
				content: t('dc.interaction.minecraftData.notLinked', {
					userId: targetUser.id
				}),
				flags: [MessageFlags.Ephemeral]
			});
			return;
		}

		await interaction.reply({
			content: t('dc.interaction.minecraftData.summary', {
				userId: targetUser.id,
				playerId: escapeDiscordId(userData.playerid),
				uuid: userData.playeruuid
			}),
			flags: [MessageFlags.Ephemeral]
		});
	},
};
