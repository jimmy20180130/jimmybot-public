const { ApplicationCommandType, ContextMenuCommandBuilder, EmbedBuilder, MessageFlags, ActionRowBuilder, StringSelectMenuBuilder } = require('discord.js');
const BetRecord = require('../../../models/betRecord');
const RecordTemplate = require('../../../models/recordTemplate');
const User = require('../../../models/user');
const { readConfig, findBot } = require('../../../configuration/configService');
const { t } = require('../../../messages/i18n');
const { isDiscordAdmin } = require('../../../configuration/permissions');
const { money, escapeDiscordId, normalizeBotKey } = require('../../../messages/format');
const { normalizeTemplateCurrencyFilters } = require('../../recordFilters');

module.exports = {
    data: new ContextMenuCommandBuilder()
        .setName('recordTemplate')
        .setNameLocalizations({
            'zh-TW': '固定條件查詢'
        })
        .setType(ApplicationCommandType.User),

    name: 'recordTemplate',

    async execute(interaction) {
        if (interaction.isContextMenuCommand()) {
            await this.handleContextMenu(interaction);
        } else if (interaction.isStringSelectMenu()) {
            await this.handleSelectMenu(interaction);
        }
    },

    async handleContextMenu(interaction) {
        await interaction.deferReply({ flags: [MessageFlags.Ephemeral] });

        const requester = User.getByDiscordId(interaction.user.id);
        if (!requester) {
            await interaction.editReply({ content: t('dc.interaction.template.requesterNotLinked') });
            return;
        }

        const targetDiscordUser = interaction.targetUser;
        const targetUser = User.getByDiscordId(targetDiscordUser.id);

        if (!targetUser) {
            await interaction.editReply({
                content: t('dc.interaction.template.targetNotLinked', { userId: targetDiscordUser.id })
            });
            return;
        }

        // Admins, or users querying themselves, only: stops any linked user from reading another player's bet records
        const isAdmin = isDiscordAdmin(interaction);
        if (!isAdmin && targetUser.playeruuid !== requester.playeruuid) {
            await interaction.editReply({ content: t('dc.record.noPermission') });
            return;
        }

        const templates = RecordTemplate.listOwn(interaction.user.id, 25);
        if (!templates || templates.length === 0) {
            await interaction.editReply({
                content: t('dc.interaction.template.emptyTemplate')
            });
            return;
        }

        const selectMenu = new StringSelectMenuBuilder()
            .setCustomId(`recordTemplate_${targetDiscordUser.id}`)
            .setPlaceholder(t('dc.interaction.template.selectPlaceholder') || '請選擇一個查詢模板')
            .addOptions(templates.map(template => ({
                label: String(template.name).slice(0, 100),
                value: String(template.name).slice(0, 100)
            })));

        const row = new ActionRowBuilder().addComponents(selectMenu);

        await interaction.editReply({
            content: t('dc.interaction.template.selectPrompt') || '請選擇您想使用的查詢模板:',
            components: [row]
        });
    },

    async handleSelectMenu(interaction) {
        await interaction.deferUpdate();

        const requester = User.getByDiscordId(interaction.user.id);
        if (!requester) {
            await interaction.editReply({ content: t('dc.interaction.template.requesterNotLinked'), components: [] });
            return;
        }

        const targetDiscordId = interaction.customId.split('_')[1];
        const targetUser = User.getByDiscordId(targetDiscordId);

        if (!targetUser) {
            await interaction.editReply({
                content: t('dc.interaction.template.targetNotLinked', { userId: targetDiscordId }),
                components: []
            });
            return;
        }

        const isAdmin = isDiscordAdmin(interaction);
        if (!isAdmin && targetUser.playeruuid !== requester.playeruuid) {
            await interaction.editReply({ content: t('dc.record.noPermission'), components: [] });
            return;
        }

        const templateName = interaction.values[0];
        const template = RecordTemplate.getByOwnerAndName(interaction.user.id, templateName);
        
        if (!template) {
            await interaction.editReply({
                content: t('dc.interaction.template.notFound') || '找不到指定的模板',
                components: []
            });
            return;
        }

        const config = readConfig();
        const botKey = normalizeBotKey(template.filters?.bot || null);

        let botDisplayName = t('dc.interaction.template.allBots');
        if (botKey) {
            const botConfig = findBot(config.bots, botKey);
            botDisplayName = botConfig?.username || t('dc.interaction.template.unknownBot');
        }

        const templateEm = normalizeTemplateCurrencyFilters(template.filters?.emerald);
        const templateCoin = normalizeTemplateCurrencyFilters(template.filters?.coin);

        const emFilters = {
            playeruuid: targetUser.playeruuid,
            bot: botKey || null,
            currency: 'emerald',
            startTime: templateEm.startTime,
            endTime: templateEm.endTime,
            minAmount: templateEm.minAmount,
            maxAmount: templateEm.maxAmount
        };

        const coinFilters = {
            playeruuid: targetUser.playeruuid,
            bot: botKey || null,
            currency: 'coin',
            startTime: templateCoin.startTime,
            endTime: templateCoin.endTime,
            minAmount: templateCoin.minAmount,
            maxAmount: templateCoin.maxAmount
        };

        const emStats = BetRecord.getStats(emFilters);
        const coinStats = BetRecord.getStats(coinFilters);

        const formatStats = (stats) => {
            const bet = stats.totalBetAmount || 0;
            const count = stats.totalBets || 0;
            return t('dc.interaction.template.stats', { bet: money(bet), count });
        };

        const fields = [
            { name: t('dc.interaction.template.fieldPlayerId'), value: escapeDiscordId(targetUser.playerid || targetUser.playeruuid), inline: true },
            {
                name: t('dc.interaction.template.fieldDiscord'),
                value: targetUser.discordid ? `<@${targetUser.discordid}>` : t('dc.interaction.template.unbound'),
                inline: true
            },
            { name: t('dc.interaction.template.fieldQueryBot'), value: botDisplayName, inline: true },
            { name: t('dc.interaction.template.fieldPlayerUuid'), value: targetUser.playeruuid, inline: false }
        ];

        if (emFilters.startTime || emFilters.endTime) {
            fields.push({
                name: t('dc.interaction.template.fieldEmeraldPeriod'),
                value: `${emFilters.startTime || t('dc.interaction.template.rangeStart')} ~ ${emFilters.endTime || t('dc.interaction.template.rangeEnd')}`,
                inline: false
            });
        }
        fields.push({ name: t('dc.interaction.template.fieldEmerald'), value: formatStats(emStats), inline: false });

        if (coinFilters.startTime || coinFilters.endTime) {
            fields.push({
                name: t('dc.interaction.template.fieldCoinPeriod'),
                value: `${coinFilters.startTime || t('dc.interaction.template.rangeStart')} ~ ${coinFilters.endTime || t('dc.interaction.template.rangeEnd')}`,
                inline: false
            });
        }
        fields.push({ name: t('dc.interaction.template.fieldCoin'), value: formatStats(coinStats), inline: false });
        fields.push({ name: t('dc.interaction.template.fieldTemplate'), value: template.name, inline: false });

        const imageUrl = `https://minotar.net/helm/${targetUser.playeruuid}/64.png`;
        const embed = new EmbedBuilder()
            .setTitle(t('dc.interaction.template.embedTitle'))
            .setDescription(t('dc.interaction.template.embedDesc', { userId: targetDiscordId }))
            .addFields(fields)
            .setColor('#313338')
            .setThumbnail(imageUrl)
            .setFooter({ text: t('dc.interaction.template.embedFooter'), iconURL: 'https://cdn.discordapp.com/icons/1173075041030787233/bbf79773eab98fb335edc9282241f9fe.webp?size=1024&format=webp&width=0&height=256' })
            .setTimestamp();

        await interaction.editReply({ content: '', embeds: [embed], components: [] });
    },
};
