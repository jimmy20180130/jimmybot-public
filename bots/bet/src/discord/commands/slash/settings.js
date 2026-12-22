const { SlashCommandBuilder, MessageFlags } = require('discord.js');
const User = require('../../../models/user');
const { readConfig, writeConfig, findBot } = require('../../../configuration/configService');
const { t } = require('../../../messages/i18n');
const { isDiscordAdmin, getAdmins } = require('../../../configuration/permissions');
const { readCatalog, fieldsOf, currentValue, parseValue, setField } = require('../../../minecraft/games/settings');
const BET_DEFAULTS = require('../../../minecraft/betDefaults');
const { autocompleteBots, truncateDiscord } = require('../../recordFilters');
const { SERVER_URL } = require('../../../licensing/serverKey');
const Logger = require('../../../logging/logger');

const logger = new Logger('Discord');
const HAS_LICENSE = Boolean(SERVER_URL);

const data = new SlashCommandBuilder()
        .setName('settings')
        .setNameLocalizations({
            'zh-TW': '設定'
        })
        .setDescription('Bot settings')
        .setDescriptionLocalizations({
            'zh-TW': 'Bot 設定'
        })
        .addSubcommand(subcommand =>
            subcommand
                .setName('bet')
                .setNameLocalizations({
                    'zh-TW': '下注'
                })
                .setDescription('Bet settings')
                .setDescriptionLocalizations({
                    'zh-TW': '下注設定'
                })
                .addStringOption(option =>
                    option.setName('bot')
                        .setNameLocalizations({
                            'zh-TW': '機器人'
                        })
                        .setDescription('Bot to manage')
                        .setDescriptionLocalizations({
                            'zh-TW': '要選取的機器人'
                        })
                        .setAutocomplete(true)
                        .setRequired(true)
                )
                .addIntegerOption(option =>
                    option.setName('emax')
                        .setNameLocalizations({
                            'zh-TW': '綠寶石最大下注金額'
                        })
                        .setDescription('Maximum emerald bet amount')
                        .setDescriptionLocalizations({
                            'zh-TW': '綠寶石最大下注金額'
                        })
                )
                .addIntegerOption(option =>
                    option.setName('emin')
                        .setNameLocalizations({
                            'zh-TW': '綠寶石最小下注金額'
                        })
                        .setDescription('Minimum emerald bet amount')
                        .setDescriptionLocalizations({
                            'zh-TW': '綠寶石最小下注金額'
                        })
                )
                .addIntegerOption(option =>
                    option.setName('cmax')
                        .setNameLocalizations({
                            'zh-TW': '村民錠最大下注金額'
                        })
                        .setDescription('Maximum coin bet amount')
                        .setDescriptionLocalizations({
                            'zh-TW': '村民錠最大下注金額'
                        })
                )
                .addIntegerOption(option =>
                    option.setName('cmin')
                        .setNameLocalizations({
                            'zh-TW': '村民錠最小下注金額'
                        })
                        .setDescription('Minimum coin bet amount')
                        .setDescriptionLocalizations({
                            'zh-TW': '村民錠最小下注金額'
                        })
                )
                .addNumberOption(option =>
                    option.setName('eodds')
                        .setNameLocalizations({
                            'zh-TW': '綠寶石賠率'
                        })
                        .setDescription('Odds for the emerald bet (Decimal, default 1.85)')
                        .setDescriptionLocalizations({
                            'zh-TW': '綠寶石下注賠率 (小數，預設 1.85)'
                        })
                )
                .addNumberOption(option =>
                    option.setName('codds')
                        .setNameLocalizations({
                            'zh-TW': '村民錠賠率'
                        })
                        .setDescription('Odds for the coin bet (Decimal, default 1.85)')
                        .setDescriptionLocalizations({
                            'zh-TW': '村民錠下注賠率 (小數，預設 1.85)'
                        })
                )

        )
        .addSubcommand(subcommand =>
            subcommand
                .setName('admins')
                .setNameLocalizations({
                    'zh-TW': '管理員'
                })
                .setDescription('Admins: can use admin commands in game and on Discord')
                .setDescriptionLocalizations({
                    'zh-TW': '管理員名單 (遊戲內與 Discord 的管理指令都能用)'
                })
                .addStringOption(option =>
                    option.setName('action')
                        .setNameLocalizations({
                            'zh-TW': '動作'
                        })
                        .setDescription('Action to perform')
                        .setDescriptionLocalizations({
                            'zh-TW': '要執行的動作'
                        })
                        .addChoices(
                            { name: 'add', value: 'add' },
                            { name: 'remove', value: 'remove' },
                            { name: 'list', value: 'show' },
                        )
                        .setRequired(true)
                )
                .addStringOption(option =>
                    option.setName('player')
                        .setNameLocalizations({
                            'zh-TW': '玩家名稱'
                        })
                        .setDescription('Minecraft ID to add/remove (not needed for list)')
                        .setDescriptionLocalizations({
                            'zh-TW': '要加入/移除的 Minecraft ID (列出時不需要)'
                        })
                        .setAutocomplete(true)
                )
        )
        .addSubcommand(subcommand =>
            subcommand
                .setName('channel')
                .setNameLocalizations({
                    'zh-TW': '頻道'
                })
                .setDescription('Channel settings')
                .setDescriptionLocalizations({
                    'zh-TW': '頻道設定'
                })
                .addStringOption(option =>
                    option.setName('bot')
                        .setNameLocalizations({
                            'zh-TW': '機器人'
                        })
                        .setDescription('Bot to manage')
                        .setDescriptionLocalizations({
                            'zh-TW': '要選取的機器人'
                        })
                        .setRequired(true)
                        .setAutocomplete(true)
                )
                .addChannelOption(option =>
                    option.setName('bet')
                        .setNameLocalizations({
                            'zh-TW': '下注紀錄'
                        })
                        .setDescription('Channel for bet records')
                        .setDescriptionLocalizations({
                            'zh-TW': '下注紀錄頻道'
                        })
                )
                .addChannelOption(option =>
                    option.setName('console')
                        .setNameLocalizations({
                            'zh-TW': '控制台'
                        })
                        .setDescription('Channel for console messages')
                        .setDescriptionLocalizations({
                            'zh-TW': '控制台頻道'
                        })
                )
        )
        .addSubcommand(subcommand =>
            subcommand
                .setName('advertisement')
                .setNameLocalizations({
                    'zh-TW': '自動發話'
                })
                .setDescription('Auto message settings')
                .setDescriptionLocalizations({
                    'zh-TW': '自動發話設定'
                })
                .addStringOption(option =>
                    option.setName('bot')
                        .setNameLocalizations({
                            'zh-TW': '機器人'
                        })
                        .setDescription('Bot to manage')
                        .setDescriptionLocalizations({
                            'zh-TW': '要選取的機器人'
                        })
                        .setRequired(true)
                        .setAutocomplete(true)
                )
                .addStringOption(option =>
                    option.setName('action')
                        .setNameLocalizations({
                            'zh-TW': '動作'
                        })
                        .setDescription('Action to perform')
                        .setDescriptionLocalizations({
                            'zh-TW': '要執行的動作'
                        })
                        .addChoices(
                            { name: 'add', value: 'add' },
                            { name: 'edit', value: 'edit' },
                            { name: 'view', value: 'view' },
                        )
                        .setRequired(true)
                )
                .addIntegerOption(option =>
                    option.setName('index')
                        .setNameLocalizations({
                            'zh-TW': '編號'
                        })
                        .setDescription('Message index (1-based) for edit/view')
                        .setDescriptionLocalizations({
                            'zh-TW': '要編輯/查看的訊息編號 (從 1 開始)'
                        })
                        .setMinValue(1)
                )
                .addStringOption(option =>
                    option.setName('message')
                        .setNameLocalizations({
                            'zh-TW': '訊息'
                        })
                        .setDescription('Message content for add/edit')
                        .setDescriptionLocalizations({
                            'zh-TW': '新增/編輯的訊息內容'
                        })
                )
                .addIntegerOption(option =>
                    option.setName('wait')
                        .setNameLocalizations({
                            'zh-TW': '等待秒數'
                        })
                        .setDescription('Delay seconds after this message (>= 1)')
                        .setDescriptionLocalizations({
                            'zh-TW': '此訊息發送後等待秒數 (>= 1)'
                        })
                        .setMinValue(1)
                )
        );

if (HAS_LICENSE) {
    data.addSubcommand(subcommand =>
        subcommand
            .setName('game')
            .setNameLocalizations({
                'zh-TW': '玩法'
            })
            .setDescription('Paid game settings (odds, announcements)')
            .setDescriptionLocalizations({
                'zh-TW': '付費玩法設定 (賠率，公告訊息)'
            })
            .addStringOption(option =>
                option.setName('bot')
                    .setNameLocalizations({
                        'zh-TW': '機器人'
                    })
                    .setDescription('Bot to manage')
                    .setDescriptionLocalizations({
                        'zh-TW': '要選取的機器人'
                    })
                    .setRequired(true)
                    .setAutocomplete(true)
            )
            .addStringOption(option =>
                option.setName('game')
                    .setNameLocalizations({
                        'zh-TW': '玩法'
                    })
                    .setDescription('Game to configure')
                    .setDescriptionLocalizations({
                        'zh-TW': '要設定的玩法'
                    })
                    .setRequired(true)
                    .setAutocomplete(true)
            )
            .addStringOption(option =>
                option.setName('item')
                    .setNameLocalizations({
                        'zh-TW': '項目'
                    })
                    .setDescription('Setting to view or change (leave empty to list all)')
                    .setDescriptionLocalizations({
                        'zh-TW': '要查看或修改的項目 (不填 = 列出全部)'
                    })
                    .setAutocomplete(true)
            )
            .addStringOption(option =>
                option.setName('value')
                    .setNameLocalizations({
                        'zh-TW': '數值'
                    })
                    .setDescription('New value, - = reset to default')
                    .setDescriptionLocalizations({
                        'zh-TW': '新的值，填 - 回到預設'
                    })
            )
    );
}

module.exports = {
    data,

    async autocomplete(interaction) {
        if (!isDiscordAdmin(interaction)) {
            await interaction.respond([]);
            return;
        }

        const focusedOption = interaction.options.getFocused(true);
        const focusedValue = String(focusedOption.value || '');
        const needle = focusedValue.toLowerCase();

        if (focusedOption.name === 'player') {
            const choices = User.searchPlayers(focusedValue)
                .filter(choice => choice.playerid)
                .slice(0, 25);
            await interaction.respond(
                choices.map(choice => ({ name: choice.playerid, value: choice.playerid }))
            );
        } else if (focusedOption.name === 'bot') {
            await interaction.respond(autocompleteBots(readConfig().bots, focusedValue));
        } else if (focusedOption.name === 'game') {
            const choices = Object.entries(readCatalog(findBot(readConfig().bots, interaction.options.getString('bot')) ?? {}))
                .map(([id, game]) => ({ name: `${game.name} (${id})`, value: id }))
                .filter(choice => choice.name.toLowerCase().includes(needle));
            await interaction.respond(choices.slice(0, 25));
        } else if (focusedOption.name === 'item') {
            const catalog = readCatalog(findBot(readConfig().bots, interaction.options.getString('bot')) ?? {});
            const gameId = interaction.options.getString('game');
            const settings = Object.hasOwn(catalog, gameId) ? catalog[gameId]?.settings : null;
            const choices = (settings ? fieldsOf(settings) : [])
                .map(field => ({ name: field.label.slice(0, 100), value: field.key }))
                .filter(choice => choice.name.toLowerCase().includes(needle) || choice.value.toLowerCase().includes(needle));
            await interaction.respond(choices.slice(0, 25));
        }
    },

    async execute(interaction) {
        await interaction.deferReply({ flags: [MessageFlags.Ephemeral] });

        if (!isDiscordAdmin(interaction)) {
            await interaction.editReply({ content: t('dc.settings.noPermission') });
            return;
        }

        const subcommand = interaction.options.getSubcommand();

        switch (subcommand) {
            case 'bet': {
                const bot = interaction.options.getString('bot');
                const emax = interaction.options.getInteger('emax');
                const emin = interaction.options.getInteger('emin');
                const cmax = interaction.options.getInteger('cmax');
                const cmin = interaction.options.getInteger('cmin');
                const eodds = interaction.options.getNumber('eodds');
                const codds = interaction.options.getNumber('codds');
                await betSettings(interaction, bot, emax, emin, cmax, cmin, eodds, codds);
                break;
            }

            case 'channel': {
                const channelBot = interaction.options.getString('bot');
                const betChannel = interaction.options.getChannel('bet');
                const consoleChannel = interaction.options.getChannel('console');
                await channelSettings(interaction, channelBot, betChannel ? betChannel.id : null, consoleChannel ? consoleChannel.id : null);
                break;
            }

            case 'admins':
                await adminSettings(interaction, interaction.options.getString('action'), interaction.options.getString('player'));
                break;

            case 'advertisement': {
                const autoBot = interaction.options.getString('bot');
                const autoAction = interaction.options.getString('action');
                const autoIndex = interaction.options.getInteger('index');
                const autoMessage = interaction.options.getString('message');
                const autoWait = interaction.options.getInteger('wait');
                await autoMessageSettings(interaction, autoBot, autoAction, autoIndex, autoMessage, autoWait);
                break;
            }

            case 'game':
                if (!HAS_LICENSE) return;
                await gameSettings(
                    interaction,
                    interaction.options.getString('bot'),
                    interaction.options.getString('game'),
                    interaction.options.getString('item'),
                    interaction.options.getString('value')
                );
                break;
        }
    },
};

function ensureAutoMessages(targetBot) {
    if (!Array.isArray(targetBot.autoMessages)) {
        targetBot.autoMessages = [];
    }
    return targetBot.autoMessages;
}

function formatAutoMessageList(messages) {
    return messages
        .map((entry, idx) => `${idx + 1}. [${Number(entry.waitSeconds)}s] ${entry.message}`)
        .join('\n');
}

function validateBetNumbers(targetBot, { emax, emin, cmax, cmin, eodds, codds }) {
    for (const [label, value] of [['綠寶石賠率', eodds], ['村民錠賠率', codds]]) {
        if (value !== null && (!Number.isFinite(value) || value < 0)) return `${label}需為 0 以上的數字`;
    }
    for (const [label, value] of [['綠寶石最小下注金額', emin], ['綠寶石最大下注金額', emax], ['村民錠最小下注金額', cmin], ['村民錠最大下注金額', cmax]]) {
        if (value !== null && (!Number.isSafeInteger(value) || value < 1)) return `${label}需為 1 以上的整數`;
    }
    const nextEmin = emin ?? Number(targetBot.emin ?? BET_DEFAULTS.emin);
    const nextEmax = emax ?? Number(targetBot.emax ?? BET_DEFAULTS.emax);
    if (nextEmin > nextEmax) return '綠寶石下注下限不得大於上限';
    const nextCmin = cmin ?? Number(targetBot.cmin ?? BET_DEFAULTS.cmin);
    const nextCmax = cmax ?? Number(targetBot.cmax ?? BET_DEFAULTS.cmax);
    if (nextCmin > nextCmax) return '村民錠下注下限不得大於上限';
    return null;
}

async function betSettings(interaction, bot, emax, emin, cmax, cmin, eodds, codds) {
    try {
        const config = readConfig();
        const targetBot = findBot(config.bots, bot);
        if (!targetBot) {
            await interaction.editReply({ content: t('dc.roles.botNotFound') });
            return;
        }

        const validationError = validateBetNumbers(targetBot, { emax, emin, cmax, cmin, eodds, codds });
        if (validationError) {
            await interaction.editReply({ content: validationError });
            return;
        }

        if (emax !== null) targetBot.emax = Number(emax);
        if (emin !== null) targetBot.emin = Number(emin);
        if (cmax !== null) targetBot.cmax = Number(cmax);
        if (cmin !== null) targetBot.cmin = Number(cmin);
        if (eodds !== null) targetBot.eodds = Number(eodds);
        if (codds !== null) targetBot.codds = Number(codds);

        writeConfig(config);
        await interaction.editReply({ content: t('dc.settings.betUpdated') });
    } catch (error) {
        logger.warn(`更新下注設定失敗: ${error?.message}`);
        await interaction.editReply({ content: t('dc.settings.betUpdateFailed') });
    }
}

async function channelSettings(interaction, bot, betChannel, consoleChannel) {
    try {
        const config = readConfig();
        const targetBot = findBot(config.bots, bot);
        if (!targetBot) {
            await interaction.editReply({ content: t('dc.roles.botNotFound') });
            return;
        }

        if (betChannel !== null) targetBot.betRecordChannelID = String(betChannel);
        if (consoleChannel !== null) targetBot.consoleChannelID = String(consoleChannel);

        writeConfig(config);
        await interaction.editReply({ content: t('dc.settings.channelUpdated') });
    } catch (error) {
        logger.warn(`更新頻道設定失敗: ${error?.message}`);
        await interaction.editReply({ content: t('dc.settings.channelUpdateFailed') });
    }
}

async function adminSettings(interaction, action, playerName) {
    const reply = (key, vars) => interaction.editReply({ content: t(key, vars) });
    try {
        const config = readConfig();
        config.general ??= {};
        if (!config.general.admins) {
            // First edit: move the old whitelist into admins, so only one list remains
            config.general.admins = getAdmins(config);
            delete config.general.whitelist;
            for (const bot of config.bots || []) delete bot.whitelist;
        }
        const admins = config.general.admins;
        const trimmedName = String(playerName || '').trim();
        const index = admins.findIndex(name => String(name).toLowerCase() === trimmedName.toLowerCase());

        if (action === 'show') {
            return reply('dc.settings.adminList', { list: admins.length > 0 ? admins.join(', ') : t('common.none') });
        }
        if (!trimmedName) {
            return reply('dc.settings.adminNeedPlayer');
        }
        if (action === 'add') {
            if (index !== -1) return reply('dc.settings.adminAlreadyExists', { playerName: trimmedName });
            admins.push(trimmedName);
        } else {
            if (index === -1) return reply('dc.settings.adminNotExists', { playerName: trimmedName });
            admins.splice(index, 1);
        }

        writeConfig(config);
        return reply(action === 'add' ? 'dc.settings.adminAdded' : 'dc.settings.adminRemoved', { playerName: trimmedName });
    } catch (error) {
        logger.warn(`更新管理員失敗: ${error?.message}`);
        return reply('dc.settings.adminUpdateFailed');
    }
}

async function autoMessageSettings(interaction, bot, action, index, message, waitSeconds) {
    try {
        const config = readConfig();
        const targetBot = findBot(config.bots, bot);
        if (!targetBot) {
            await interaction.editReply({ content: t('dc.roles.botNotFound') });
            return;
        }
        const autoMessages = ensureAutoMessages(targetBot);
        const trimmedMessage = typeof message === 'string' ? message.trim() : null;

        switch (action) {
            case 'add': {
                if (!trimmedMessage || waitSeconds === null || !Number.isSafeInteger(waitSeconds) || waitSeconds < 1) {
                    await interaction.editReply({ content: t('dc.settings.autoMessageNeedAddFields') });
                    return;
                }

                autoMessages.push({
                    message: trimmedMessage,
                    waitSeconds: Number(waitSeconds)
                });
                writeConfig(config);
                await interaction.editReply({
                    content: t('dc.settings.autoMessageAdded', {
                        index: autoMessages.length,
                        waitSeconds,
                        message: trimmedMessage
                    })
                });
                break;
            }

            case 'edit': {
                if (index === null) {
                    await interaction.editReply({ content: t('dc.settings.autoMessageNeedEditIndex') });
                    return;
                }
                if (message === null && waitSeconds === null) {
                    await interaction.editReply({ content: t('dc.settings.autoMessageNeedEditFields') });
                    return;
                }
                if ((message !== null && !trimmedMessage) || (waitSeconds !== null && (!Number.isSafeInteger(waitSeconds) || waitSeconds < 1))) {
                    await interaction.editReply({ content: t('dc.settings.autoMessageNeedAddFields') });
                    return;
                }

                const targetIndex = index - 1;
                if (targetIndex < 0 || targetIndex >= autoMessages.length) {
                    await interaction.editReply({
                        content: t('dc.settings.autoMessageIndexNotFound', { index })
                    });
                    return;
                }

                if (trimmedMessage !== null) {
                    autoMessages[targetIndex].message = trimmedMessage;
                }
                if (waitSeconds !== null) {
                    autoMessages[targetIndex].waitSeconds = Number(waitSeconds);
                }

                writeConfig(config);
                await interaction.editReply({
                    content: t('dc.settings.autoMessageEdited', {
                        index,
                        waitSeconds: autoMessages[targetIndex].waitSeconds,
                        message: autoMessages[targetIndex].message
                    })
                });
                break;
            }

            case 'view': {
                if (autoMessages.length === 0) {
                    await interaction.editReply({ content: t('dc.settings.autoMessageEmpty') });
                    return;
                }

                if (index !== null) {
                    const targetIndex = index - 1;
                    const entry = autoMessages[targetIndex];
                    if (!entry) {
                        await interaction.editReply({
                            content: t('dc.settings.autoMessageIndexNotFound', { index })
                        });
                        return;
                    }

                    await interaction.editReply({
                        content: truncateDiscord(t('dc.settings.autoMessageSingle', {
                            index,
                            waitSeconds: Number(entry.waitSeconds),
                            message: entry.message
                        }))
                    });
                    return;
                }

                await interaction.editReply({
                    content: truncateDiscord(t('dc.settings.autoMessageList', {
                        list: formatAutoMessageList(autoMessages)
                    }))
                });
                break;
            }

            default:
                await interaction.editReply({ content: t('common.unknownError') });
                break;
        }
    } catch (error) {
        logger.warn(`更新自動訊息失敗: ${error?.message}`);
        await interaction.editReply({ content: t('dc.settings.autoMessageUpdateFailed') });
    }
}

// Paid game [bots.<game id>]: no item = list all; item without a value = show it; both = change it (- = back to the default)
async function gameSettings(interaction, bot, gameId, item, input) {
    const reply = content => interaction.editReply({ content: truncateDiscord(content) });
    try {
        const config = readConfig();
        const targetBot = findBot(config.bots, bot);
        if (!targetBot) return reply(t('dc.roles.botNotFound'));
        const catalog = readCatalog(targetBot);
        const game = Object.hasOwn(catalog, gameId) ? catalog[gameId] : null;
        if (!game) return reply(t('dc.settings.gameUnknown'));
        const fields = fieldsOf(game.settings);
        const options = targetBot[gameId] ?? {};
        const vars = { bot: targetBot.username, game: game.name, vars: game.settings.vars || t('common.none') };

        if (item === null) {
            const list = fields.map(field => `- ${field.label}: \`${currentValue(options, field)}\``).join('\n');
            return reply(t('dc.settings.gameList', { ...vars, list }));
        }

        const field = fields.find(f => f.key === item || f.label === item);
        if (!field) return reply(t('dc.settings.gameItemUnknown', { ...vars, item }));
        if (input === null) {
            return reply(t('dc.settings.gameItem', { ...vars, label: field.label, value: currentValue(options, field), default: field.default }));
        }

        const parsed = input.trim() === '-' ? { value: undefined } : parseValue(field, input);
        if (parsed.error) return reply(t('dc.settings.gameInvalid', { label: field.label, error: parsed.error }));
        setField(targetBot, gameId, game.settings, field, parsed.value);
        writeConfig(config);
        return reply(t('dc.settings.gameUpdated', { ...vars, label: field.label, value: currentValue(targetBot[gameId], field) }));
    } catch (error) {
        logger.warn(`更新玩法設定失敗: ${error?.message}`);
        return reply(t('dc.settings.gameUpdateFailed'));
    }
}
