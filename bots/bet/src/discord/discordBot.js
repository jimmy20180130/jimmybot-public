const EventEmitter = require('node:events');
const { Client, Collection, Events, GatewayIntentBits, REST, Routes, MessageFlags } = require('discord.js');
const Logger = require('../logging/logger');
const { readConfig, botKeyOf } = require('../configuration/configService');
const { rankPerks, loadMembers } = require('./ranks');
const { t } = require('../messages/i18n');
const { resolveDiscordUser } = require('../accountLinking/linkService');
const { betRecordEmbed, commandLogEmbed } = require('./embeds');
const {
    slashEntries,
    interactionEntries,
    clearModuleCache,
} = require('./commands/manifest');

const ANSI_RE = new RegExp(`${String.fromCharCode(27)}\\[[0-9;]*m`, 'g');

// discord command -> sub opt:value
function formatInteractionArgs(interaction) {
    const walk = (opts) => (opts || []).flatMap(o =>
        o.options ? [o.name, ...walk(o.options)] : (o.value !== undefined ? [`${o.name}:${o.value}`] : [o.name])
    );
    return walk(interaction.options?.data).join(' ');
}

/**
 * Events:
 *   'consoleInput' (botKey, content, authorName)  someone typed in a bot's console channel
 *   'sync' (botKey, type, data)                   data to upload to the license server (botKey null = all bots)
 * centralLink(query): wired to License.link by index.js, looks up the central link of an unknown user
 */
class DiscordBot extends EventEmitter {
    constructor() {
        super();
        this.logger = new Logger('Discord');
        this.commands = new Collection();
        this.centralLink = null;
        this.interactions = new Collection();

        this.client = new Client({
            intents: [
                GatewayIntentBits.Guilds,
                GatewayIntentBits.GuildMembers,
                GatewayIntentBits.GuildMessages,
                GatewayIntentBits.MessageContent,
            ]
        });
    }

    // A player's rank bonus / sign-in reward on one bot (sum of all their ranks)
    rankPerks(discordId, botKey) {
        return rankPerks(this.client, discordId, botKey);
    }

    _loadConfig() {
        try {
            return readConfig();
        } catch (error) {
            this.logger.warn('無法讀取設定檔:', error);
            throw error;
        }
    }

    async start() {
        try {
            await this._loadSlashCommands();
            await this._loadInteractions();

            this._setupEvents();
            const botConfig = this._loadConfig().discord;
            if (!botConfig?.discordBotToken) {
                throw new Error('找不到 Discord Bot Token');
            }

            await this.client.login(botConfig.discordBotToken);

            if (botConfig.discordApplicationID) {
                await this._registerCommands(botConfig.discordBotToken, botConfig.discordApplicationID);
            } else {
                throw new Error('找不到 Discord Application ID');
            }

        } catch (error) {
            this.logger.error('Discord Bot 啟動失敗:', error?.message);
        }
    }

    async _loadSlashCommands() {
        for (const { file, load } of slashEntries) {
            try {
                clearModuleCache(`./slash/${file}`);
                const command = load();

                if ('data' in command && 'execute' in command) {
                    this.commands.set(command.data.name, command);
                    this.logger.debug(`Loaded command: ${command.data.name}`);
                } else {
                    this.logger.warn(`${file} 缺少必要的 "data" 或 "execute" 屬性`);
                }
            } catch (error) {
                this.logger.warn(`載入 ${file} 時發生錯誤:`, error);
            }
        }
    }

    async _loadInteractions() {
        for (const { file, load } of interactionEntries) {
            try {
                clearModuleCache(`./interactions/${file}`);
                const interaction = load();

                if ('name' in interaction && 'execute' in interaction) {
                    this.interactions.set(interaction.name, interaction);
                    this.logger.debug(`已載入 interactions command: ${interaction.name}`);
                } else {
                    this.logger.warn(`${file} 缺少必要的 "name" 或 "execute" 屬性`);
                }
            } catch (error) {
                this.logger.warn(`載入 ${file} 時發生錯誤:`, error);
            }
        }
    }

    async _registerCommands(token, applicationId) {
        const commands = [];
        this.commands.forEach(command => {
            commands.push(command.data.toJSON());
        });
        this.interactions.forEach(interaction => {
            if (interaction.data) {
                commands.push(interaction.data.toJSON());
            }
        });

        const rest = new REST().setToken(token);

        try {
            this.logger.info(`開始重新整理 ${commands.length} 個應用程式 (/) 指令`);

            const data = await rest.put(
                Routes.applicationCommands(applicationId),
                { body: commands },
            );

            this.logger.info(`成功重新載入 ${data.length} 個應用程式 (/) 指令`);
        } catch (error) {
            this.logger.warn('註冊指令時發生錯誤:', error);
        }
    }

    _setupEvents() {
        this.client.once(Events.ClientReady, async c => {
            this.logger.info(`已登入為 ${c.user.tag}`);
            await loadMembers(this.client, this.logger);
        });

        this.client.on(Events.InteractionCreate, async interaction => {
            await this._handleInteraction(interaction);
        });

        this.client.on(Events.MessageCreate, async message => {
            await this._handleConsoleMessageRelay(message);
        });

        this.client.on('mcfSync', (botKey, type, data) => this.emit('sync', botKey, type, data));
    }

    async _handleConsoleMessageRelay(message) {
        if (!message || message.author?.bot || !message.channelId) {
            return;
        }

        // Collapse line breaks: Minecraft kicks clients that send CR/LF in chat packets
        const content = message.content?.replace(/[\r\n]+/g, ' ').trim();
        if (!content) {
            return;
        }

        let config;
        try {
            config = this._loadConfig();
        } catch {
            return;
        }
        const botConfigs = Array.isArray(config?.bots) ? config.bots : [];
        const authorName = message.member?.displayName || message.author?.username || 'DiscordUser';

        for (const botConfig of botConfigs) {
            if (String(botConfig?.consoleChannelID || '') !== message.channelId) {
                continue;
            }

            this.emit('consoleInput', botKeyOf(botConfig), content, authorName);
        }
    }

    async _handleInteraction(interaction) {
        // If this Discord account is unknown locally, ask the central server first. Discord requires a reply within 3 s, so wait at most 2 s; a late answer takes effect on the next interaction
        const ctx = { centralLink: this.centralLink, emit: (event, type, data) => this.emit(event, null, type, data) };
        const lookup = resolveDiscordUser(ctx, interaction.user.id).catch(err => this.logger.warn(`查詢中央綁定失敗: ${err.message}`));
        let lookupTimer;
        try {
            await Promise.race([lookup, new Promise(resolve => { lookupTimer = setTimeout(resolve, 2000); })]);
        } finally {
            clearTimeout(lookupTimer);
        }

        if (interaction.isChatInputCommand() || interaction.isContextMenuCommand()) {
            const command = interaction.isContextMenuCommand()
                ? (this.interactions.get(interaction.commandName) || this.commands.get(interaction.commandName))
                : (this.commands.get(interaction.commandName) || this.interactions.get(interaction.commandName));

            if (!command) {
                this.logger.warn(`找不到指令 ${interaction.commandName}`);
                return;
            }

            const author = interaction.member?.displayName || interaction.user?.username || 'DiscordUser';
            this.sendCommandLog('discord', author, interaction.commandName, formatInteractionArgs(interaction));

            try {
                await command.execute(interaction);
            } catch (error) {
                this.logger.warn(`執行指令時發生錯誤:`, error);
                const content = t('core.dcBot.commandExecuteError');
                const reply = interaction.replied || interaction.deferred
                    ? interaction.followUp({ content, flags: [MessageFlags.Ephemeral] })
                    : interaction.reply({ content, flags: [MessageFlags.Ephemeral] });
                await reply.catch(() => {});
            }
        } else if (interaction.isAutocomplete()) {
            const command = this.commands.get(interaction.commandName);

            if (!command?.autocomplete) {
                this.logger.warn(`autocomplete command not found: ${interaction.commandName}`);
                return;
            }

            try {
                await command.autocomplete(interaction);
            } catch (error) {
                this.logger.error(`autocomplete error:`, error);
            }
        } else if (interaction.isButton() || interaction.isModalSubmit() || interaction.isStringSelectMenu() || interaction.isUserSelectMenu() || interaction.isRoleSelectMenu() || interaction.isChannelSelectMenu() || interaction.isMentionableSelectMenu()) {
            const customId = interaction.customId;
            let handler = this.interactions.get(customId);

            if (!handler) {
                // "record_123" -> prefix = "record"
                const prefix = customId.split('_')[0];
                handler = this.interactions.get(prefix);
            }

            if (!handler) {
                return;
            }

            try {
                await handler.execute(interaction);
            } catch (error) {
                this.logger.warn(`執行互動處理時發生錯誤:`, error);
                if (!interaction.replied && !interaction.deferred) {
                    await interaction.reply({ content: t('core.dcBot.interactionHandleError'), flags: [MessageFlags.Ephemeral] }).catch(() => {});
                }
            }
        }
    }

    async _send(channelId, payload, label) {
        if (!channelId) return;
        try {
            const channel = await this.client.channels.fetch(channelId);
            if (!channel) {
                this.logger.warn(`找不到頻道 ID: ${channelId}`);
                return;
            }
            await channel.send(payload);
        } catch (error) {
            this.logger.warn(`${label}失敗 (channelId=${channelId}):`, error?.message);
        }
    }

    async sendPaymentNotification({ discordId, target, message }) {
        if (!discordId) {
            this.logger.warn(`付款通知未送出 Discord 私訊 (玩家尚未綁定): ${target}`);
            return;
        }
        try {
            const user = await this.client.users.fetch(discordId);
            await user.send({ content: message, allowedMentions: { parse: [] } });
        } catch (error) {
            this.logger.warn(`發送付款 Discord 私訊失敗 (${target}): ${error?.message}`);
        }
    }

    sendBetRecord(channelId, result) {
        return this._send(channelId, { embeds: [betRecordEmbed(result)] }, '發送下注結果訊息');
    }

    sendCommandLog(source, player, command, args) {
        let channelId;
        try {
            channelId = this._loadConfig()?.discord?.commandLogChannelID;
        } catch { return; }
        return this._send(channelId, { embeds: [commandLogEmbed(source, player, command, args)] }, '發送指令紀錄');
    }

    sendMsg(channelId, message) {
        const cleanMessage = String(message || '').replace(ANSI_RE, '').slice(0, 1998);
        if (!cleanMessage) return;
        return this._send(channelId, {
            content: `\`${cleanMessage}\``,
            allowedMentions: { parse: [] },
            flags: MessageFlags.SuppressNotifications
        }, '發送 Discord 訊息');
    }
}

module.exports = DiscordBot;
