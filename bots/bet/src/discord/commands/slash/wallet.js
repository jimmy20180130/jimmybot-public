const { SlashCommandBuilder, MessageFlags } = require('discord.js');
const User = require('../../../models/user');
const PlayerStats = require('../../../models/playerStats');
const minecraftDataService = require('../../../accountLinking/minecraftDataService');
const { readConfig, findBot } = require('../../../configuration/configService');
const { t } = require('../../../messages/i18n');
const { money, escapeDiscordId, normalizeBotKey } = require('../../../messages/format');
const { isDiscordAdmin } = require('../../../configuration/permissions');
const { withLock } = require('../../../database/lock');
const { autocompleteBots } = require('../../recordFilters');

module.exports = {
    data: new SlashCommandBuilder()
        .setName('wallet')
        .setNameLocalizations({
            'zh-TW': '錢包'
        })
        .setDescription('Query a player\'s wallet')
        .setDescriptionLocalizations({
            'zh-TW': '查詢玩家錢包'
        })
        .addSubcommand(subcommand =>
            subcommand
                .setName('query')
                .setNameLocalizations({
                    'zh-TW': '查詢'
                })
                .setDescription('Query a player\'s wallet')
                .setDescriptionLocalizations({
                    'zh-TW': '查詢玩家錢包'
                })
                .addStringOption(option =>
                    option
                        .setName('bot')
                        .setNameLocalizations({
                            'zh-TW': '機器人'
                        })
                        .setDescription('The bot to query')
                        .setDescriptionLocalizations({
                            'zh-TW': '要查詢的機器人'
                        })
                        .setAutocomplete(true)
                        .setRequired(true)
                )
                .addStringOption(option =>
                    option
                        .setName('player')
                        .setNameLocalizations({
                            'zh-TW': '玩家'
                        })
                        .setDescription('The player to query')
                        .setDescriptionLocalizations({
                            'zh-TW': '要查詢的玩家'
                        })
                        .setAutocomplete(true)
                )
        )
        .addSubcommand(subcommand =>
            subcommand
                .setName('add')
                .setNameLocalizations({
                    'zh-TW': '增加'
                })
                .setDescription('Add money to a player\'s wallet')
                .setDescriptionLocalizations({
                    'zh-TW': '增加玩家錢包的錢'
                })
                .addStringOption(option =>
                    option
                        .setName('bot')
                        .setNameLocalizations({
                            'zh-TW': '機器人'
                        })
                        .setDescription('The bot to add money to')
                        .setDescriptionLocalizations({
                            'zh-TW': '要增加錢的機器人'
                        })
                        .setAutocomplete(true)
                        .setRequired(true)
                )
                .addStringOption(option =>
                    option
                        .setName('player')
                        .setNameLocalizations({
                            'zh-TW': '玩家'
                        })
                        .setDescription('The player to add money to')
                        .setDescriptionLocalizations({
                            'zh-TW': '要增加錢的玩家'
                        })
                        .setAutocomplete(true)
                )
                .addUserOption(option =>
                    option
                        .setName('user')
                        .setNameLocalizations({
                            'zh-TW': /* autocorrect-disable */ 'discord帳號' /* autocorrect-enable */
                        })
                        .setDescription('The Discord user to add money to (must have a linked Minecraft account)')
                        .setDescriptionLocalizations({
                            'zh-TW': '要增加錢的 Discord 帳號 (要綁定過 Minecraft 帳號)，跟玩家擇一'
                        })
                )
                .addIntegerOption(option =>
                    option
                        .setName('eamount')
                        .setNameLocalizations({
                            'zh-TW': '綠寶石數量'
                        })
                        .setDescription('The amount of money to add')
                        .setDescriptionLocalizations({
                            'zh-TW': '要增加的綠寶石數量'
                        })
                )
                .addIntegerOption(option =>
                    option
                        .setName('camount')
                        .setNameLocalizations({
                            'zh-TW': '村民錠數量'
                        })
                        .setDescription('The amount of money to add')
                        .setDescriptionLocalizations({
                            'zh-TW': '要增加的村民錠數量'
                        })
                )
        )
        .addSubcommand(subcommand =>
            subcommand
                .setName('remove')
                .setNameLocalizations({
                    'zh-TW': '減少'
                })
                .setDescription('Remove money from a player\'s wallet')
                .setDescriptionLocalizations({
                    'zh-TW': '減少玩家錢包的錢'
                })
                .addStringOption(option =>
                    option
                        .setName('bot')
                        .setNameLocalizations({
                            'zh-TW': '機器人'
                        })
                        .setDescription('The bot to remove money from')
                        .setDescriptionLocalizations({
                            'zh-TW': '要減少錢的機器人'
                        })
                        .setAutocomplete(true)
                        .setRequired(true)
                )
                .addStringOption(option =>
                    option
                        .setName('player')
                        .setNameLocalizations({
                            'zh-TW': '玩家'
                        })
                        .setDescription('The player to remove money from')
                        .setDescriptionLocalizations({
                            'zh-TW': '要減少錢的玩家'
                        })
                        .setAutocomplete(true)
                )
                .addUserOption(option =>
                    option
                        .setName('user')
                        .setNameLocalizations({
                            'zh-TW': /* autocorrect-disable */ 'discord帳號' /* autocorrect-enable */
                        })
                        .setDescription('The Discord user to remove money from (must have a linked Minecraft account)')
                        .setDescriptionLocalizations({
                            'zh-TW': '要減少錢的 Discord 帳號 (要綁定過 Minecraft 帳號)，跟玩家擇一'
                        })
                )
                .addIntegerOption(option =>
                    option
                        .setName('eamount')
                        .setNameLocalizations({
                            'zh-TW': '綠寶石數量'
                        })
                        .setDescription('The amount of money to remove')
                        .setDescriptionLocalizations({
                            'zh-TW': '要減少的綠寶石數量'
                        })
                )
                .addIntegerOption(option =>
                    option
                        .setName('camount')
                        .setNameLocalizations({
                            'zh-TW': '村民錠數量'
                        })
                        .setDescription('The amount of money to remove')
                        .setDescriptionLocalizations({
                            'zh-TW': '要減少的村民錠數量'
                        })
                )
        )
        .addSubcommand(subcommand =>
            subcommand
                .setName('set')
                .setNameLocalizations({
                    'zh-TW': '設定'
                })
                .setDescription('Set a player\'s wallet to a specific amount')
                .setDescriptionLocalizations({
                    'zh-TW': '將玩家錢包設定為特定數量'
                })
                .addStringOption(option =>
                    option
                        .setName('bot')
                        .setNameLocalizations({
                            'zh-TW': '機器人'
                        })
                        .setDescription('The bot to set money for')
                        .setDescriptionLocalizations({
                            'zh-TW': '要設定錢的機器人'
                        })
                        .setAutocomplete(true)
                        .setRequired(true)
                )
                .addStringOption(option =>
                    option
                        .setName('player')
                        .setNameLocalizations({
                            'zh-TW': '玩家'
                        })
                        .setDescription('The player to set money for')
                        .setDescriptionLocalizations({
                            'zh-TW': '要設定錢的玩家'
                        })
                        .setAutocomplete(true)
                )
                .addUserOption(option =>
                    option
                        .setName('user')
                        .setNameLocalizations({
                            'zh-TW': /* autocorrect-disable */ 'discord帳號' /* autocorrect-enable */
                        })
                        .setDescription('The Discord user to set money for (must have a linked Minecraft account)')
                        .setDescriptionLocalizations({
                            'zh-TW': '要設定錢的 Discord 帳號 (要綁定過 Minecraft 帳號)，跟玩家擇一'
                        })
                )
                .addIntegerOption(option =>
                    option
                        .setName('eamount')
                        .setNameLocalizations({
                            'zh-TW': '綠寶石數量'
                        })
                        .setDescription('The amount of money to set')
                        .setDescriptionLocalizations({
                            'zh-TW': '要設定的綠寶石數量'
                        })
                )
                .addIntegerOption(option =>
                    option
                        .setName('camount')
                        .setNameLocalizations({
                            'zh-TW': '村民錠數量'
                        })
                        .setDescription('The amount of money to set')
                        .setDescriptionLocalizations({
                            'zh-TW': '要設定的村民錠數量'
                        })
                )
        ),
    autocomplete,
    execute
};

async function autocomplete(interaction) {
    const focusedOption = interaction.options.getFocused(true);
    const focusedValue = String(focusedOption.value || '').toLowerCase();

    if (focusedOption.name === 'player') {
        if (!isDiscordAdmin(interaction)) {
            await interaction.respond([]);
            return;
        }
        const choices = User.searchPlayers(focusedValue)
            .filter(choice => choice.playerid)
            .slice(0, 25);
        await interaction.respond(
            choices.map(choice => ({ name: choice.playerid, value: choice.playerid }))
        );
        return;
    }

    if (focusedOption.name === 'bot') {
        await interaction.respond(autocompleteBots(readConfig().bots, focusedValue));
    }
}

async function execute(interaction) {
    await interaction.deferReply({ flags: [MessageFlags.Ephemeral] });

    const subcommand = interaction.options.getSubcommand();
    const botKey = normalizeBotKey(interaction.options.getString('bot'));

    const config = readConfig();
    const botConfig = findBot(config.bots, botKey);
    const botName = botConfig?.username || botKey;

    if (subcommand === 'query') {
        const playerInput = interaction.options.getString('player');
        let targetUser = null;

        if (playerInput) {
            targetUser = User.getByPlayerId(playerInput) || User.getByUuid(playerInput);
        } else {
            targetUser = User.getByDiscordId(interaction.user.id);
            if (!targetUser) {
                await interaction.editReply({ content: t('dc.wallet.selfNotLinked') });
                return;
            }
        }

        if (!targetUser) {
            await interaction.editReply({ content: t('dc.wallet.targetNotFound') });
            return;
        }

        if (!isDiscordAdmin(interaction) && targetUser.playeruuid !== User.getByDiscordId(interaction.user.id)?.playeruuid) {
            await interaction.editReply({ content: t('dc.wallet.noPermission') });
            return;
        }

        const stats = PlayerStats.get(targetUser.playeruuid, botKey);
        await interaction.editReply({
            content: t('dc.wallet.querySummary', {
                playerId: escapeDiscordId(targetUser.playerid),
                botName,
                emerald: money(stats.emerald || 0),
                coin: money(stats.coin || 0)
            })
        });
        return;
    }

    if (!isDiscordAdmin(interaction)) {
        await interaction.editReply({ content: t('dc.wallet.noPermission') });
        return;
    }

    if (!botConfig) {
        await interaction.editReply({ content: t('dc.roles.botNotFound') });
        return;
    }

    // A given Discord account resolves to its linked Minecraft account
    const playerInput = interaction.options.getString('player');
    const discordUser = interaction.options.getUser('user');
    const targetUser = discordUser ? User.getByDiscordId(discordUser.id) : await resolveOrCreateUser(playerInput);
    if (!targetUser) {
        await interaction.editReply({ content: t(discordUser ? 'dc.wallet.targetNotFound' : 'dc.wallet.invalidPlayer') });
        return;
    }

    const eamount = interaction.options.getInteger('eamount');
    const camount = interaction.options.getInteger('camount');

    if (eamount === null && camount === null) {
        await interaction.editReply({ content: t('dc.wallet.needAmount') });
        return;
    }

    // After the wallet change: sync, reply to the admin, and DM the player if linked. The DM fails when the player has DMs closed; the wallet is still changed, and only the reply says so
    const finish = async (summaryKey, dmKey) => {
        const updated = PlayerStats.get(targetUser.playeruuid, botKey);
        interaction.client.emit('mcfSync', botKey, 'wallet', updated);
        const args = {
            botName, emerald: money(updated.emerald || 0), coin: money(updated.coin || 0),
            eamount: money(eamount || 0), camount: money(camount || 0)
        };
        const dm = targetUser.discordid && await interaction.client.users.send(targetUser.discordid, t(dmKey, args)).then(() => true, () => false);
        await interaction.editReply({
            content: t(summaryKey, { ...args, playerId: escapeDiscordId(targetUser.playerid) })
                + (dm === false ? `\n${t('dc.wallet.dmFailed')}` : '')
        });
    };

    // Share the per-player money lock with in-game wallet withdrawals and sign-in rewards so balances cannot race
    await withLock(`money:${botKey}:${targetUser.playeruuid}`, async () => {
        if (subcommand === 'add') {
            if ((eamount !== null && eamount <= 0) || (camount !== null && camount <= 0)) {
                await interaction.editReply({ content: t('dc.wallet.addAmountInvalid') });
                return;
            }

            PlayerStats.updateWallet(targetUser.playeruuid, botKey, {
                eChange: eamount || 0,
                cChange: camount || 0
            });

            await finish('dc.wallet.addSummary', 'dc.wallet.addDm');
            return;
        }

        if (subcommand === 'remove') {
            if ((eamount !== null && eamount <= 0) || (camount !== null && camount <= 0)) {
                await interaction.editReply({ content: t('dc.wallet.removeAmountInvalid') });
                return;
            }

            const current = PlayerStats.get(targetUser.playeruuid, botKey);
            const nextEmerald = (current.emerald || 0) - (eamount || 0);
            const nextCoin = (current.coin || 0) - (camount || 0);

            if (nextEmerald < 0 || nextCoin < 0) {
                await interaction.editReply({ content: t('dc.wallet.balanceCannotNegative') });
                return;
            }

            PlayerStats.updateWallet(targetUser.playeruuid, botKey, {
                eChange: -(eamount || 0),
                cChange: -(camount || 0)
            });

            await finish('dc.wallet.removeSummary', 'dc.wallet.removeDm');
            return;
        }

        if ((eamount !== null && eamount < 0) || (camount !== null && camount < 0)) {
            await interaction.editReply({ content: t('dc.wallet.setAmountInvalid') });
            return;
        }

        const current = PlayerStats.get(targetUser.playeruuid, botKey);
        const targetEmerald = eamount !== null ? eamount : (current.emerald || 0);
        const targetCoin = camount !== null ? camount : (current.coin || 0);

        PlayerStats.updateWallet(targetUser.playeruuid, botKey, {
            eChange: targetEmerald - (current.emerald || 0),
            cChange: targetCoin - (current.coin || 0)
        });

        await finish('dc.wallet.setSummary', 'dc.wallet.setDm');
    });
}

async function resolveOrCreateUser(playerInput) {
    if (!playerInput) return null;

    const known = User.getByPlayerId(playerInput) || User.getByUuid(playerInput);
    if (known) return known;

    // Create the row only for a new player found through Mojang
    const profile = await minecraftDataService.lookup(playerInput.trim());
    if (!profile) return null;

    User.create({ playeruuid: profile.uuid, playerid: profile.name });
    return User.getByUuid(profile.uuid);
}
