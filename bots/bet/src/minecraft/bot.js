const EventEmitter = require('node:events');
const net = require('node:net');
const path = require('node:path');
const mineflayer = require('mineflayer');
const { Authflow, Titles } = require('prismarine-auth');
const Logger = require('../logging/logger');
const { readBotConfig, botKeyOf } = require('../configuration/configService');
const { getAdmins } = require('../configuration/permissions');
const { PATTERNS, handleTpa, isNoise, onlineMessage, parseNumber, resolveServer } = require('./gameServer');
const { version: APP_VERSION } = require('../../package.json');
const { t } = require('../messages/i18n');
const { money } = require('../messages/format');
const { ChatQueue, startAutoMessages } = require('./chat');
const { blockUnderPlayer } = require('./world');
const { pay } = require('./payService');
const BetService = require('./betService');
const BetRecord = require('../models/betRecord');
const { executeCommand } = require('./commands');
const { saveCatalog } = require('./games/settings');
const { withLock } = require('../database/lock');

const STARTUP_TIMEOUT = 60000;
const DNS_TIMEOUT = 15000;

function resolveWithTimeout(host) {
    let timer;
    return Promise.race([
        resolveServer(host, 25565),
        new Promise(resolve => {
            timer = setTimeout(() => resolve({ host, port: 25565, address: host }), DNS_TIMEOUT);
        }),
    ]).finally(() => clearTimeout(timer));
}

// Deposit mode: money a player transfers in before the deadline is not treated as a bet
class Deposits {
    constructor() { this.until = new Map(); }
    open(player, ms) {
        for (const [name, until] of this.until) if (until <= Date.now()) this.until.delete(name);
        this.until.set(player, Date.now() + ms);
    }
    cancel(player) {
        const active = this.until.get(player) > Date.now();
        this.until.delete(player);
        return active;
    }
}

/**
 * One Minecraft account. It is also the ctx that commands / games / services receive:
 *   ctx.bot      mineflayer bot (null while disconnected)
 *   ctx.key      the bot code in the config (lower case)
 *   ctx.config() the current bot config (re-read from disk every call)
 *   ctx.say(msg) / ctx.pay(target, amount, currency)
 *   ctx.perks(discordId)  rank bonuses { bonusOdds, daily }
 *   ctx.restart() / ctx.stop()
 *   ctx.centralLink({ playeruuid, playerid })  asks the license server for the central link (License.link); null without a key
 *
 * Events (index.js forwards them to Discord):
 *   'whisper' ({ sender, message })          someone whispered the bot (games use it for player replies)
 *   'console' (text)                         message to forward to the console channel
 *   'bet'     (result)                       one bet settled
 *   'command' ({ sender, command, args })    a player used a command
 *   'online'  ({ uuid, name })               logged in to Minecraft (emitted on every reconnect); the key binds this account
 *   'sync'    (type, data)                   data to upload to the license server (whole row; the server overwrites the row)
 */
class MinecraftBot extends EventEmitter {
    /** @param {{ rankPerks?: (discordId: string, botKey: string) => { bonusOdds: number, daily: { e: number, c: number } }, centralLink?: Function }} deps */
    constructor(botConfig, { rankPerks = null, centralLink = null } = {}) {
        super();
        this.key = botKeyOf(botConfig);
        this.options = {
            username: botConfig.username || 'mcf-bet-bot',
            host: botConfig.host || 'mcfallout.net',
            auth: 'microsoft',
            version: '1.20.1',
            profilesFolder: path.join(process.cwd(), 'profiles'),
            // Same as the minecraft-protocol default, so login() and the connection share the login cache in profiles
            authTitle: Titles.MinecraftNintendoSwitch,
            deviceType: 'Nintendo',
            flow: 'live',
            onMsaCode: data => this._onMsaCode(data)
        };
        this.logger = new Logger(this.options.username, true);
        this.rankPerks = rankPerks;
        this.centralLink = centralLink;
        this.bot = null;
        this.chat = new ChatQueue(this);
        this.games = []; // No game can take bets until the license is verified
        this.bets = new BetService(this);
        this.deposits = new Deposits();
        this.stopped = false;
        this.starting = false;
        this.reconnectAttempts = 0;
        this.reconnectTimer = null;
        this.startupTimer = null;
        this.keyTimer = null;
        this.stopAutoMessages = null;
    }

    /** Log in to Microsoft only (no Minecraft connection) and return the account { uuid, name }; the login cache lives in profiles, so start() reuses it */
    async login() {
        const { username, profilesFolder, onMsaCode } = this.options;
        const { profile } = await new Authflow(username, profilesFolder, this.options, onMsaCode).getMinecraftJavaToken({ fetchProfile: true });
        if (!profile?.id) throw new Error('無法取得帳號資料，請確認帳號有 Minecraft');
        return { uuid: profile.id, name: profile.name };
    }

    config() {
        return readBotConfig(this.key);
    }

    /** Replace the licensed game list; bets in progress already hold the old game and are unaffected */
    setGames(games) {
        this.games = games;
        saveCatalog(games.filter(game => game.id !== 'normal'), this.config());
    }

    say(message, opts) {
        return this.chat.say(message, opts);
    }

    pay(target, amount, currency) {
        return pay(this, target, amount, currency);
    }

    perks(discordId) {
        return this.rankPerks?.(discordId, this.key) ?? { bonusOdds: 0, daily: { e: 0, c: 0 } };
    }

    restart() {
        this.bot?.end('restart');
    }

    stop() {
        this.stopped = true;
        clearTimeout(this.reconnectTimer);
        clearTimeout(this.startupTimer);
        clearTimeout(this.keyTimer);
        this.stopAutoMessages?.();
        this.stopAutoMessages = null;
        this.bot?.end('stop');
    }

    _reconnectDelay(reason) {
        if (reason === 'restart') {
            this.reconnectAttempts = 0;
            return 1000;
        }
        this.reconnectAttempts += 1;
        const base = Math.min(60000, 5000 * 2 ** (this.reconnectAttempts - 1));
        return Math.round(base / 2 + Math.random() * (base / 2));
    }

    _scheduleReconnect(reason) {
        const delay = this._reconnectDelay(reason);
        if (reason === 'restart') {
            this.logger.warn('Bot 正在重新啟動');
        } else {
            this.logger.warn(`連線已結束，原因: ${reason}，將於 ${Math.round(delay / 100) / 10} 秒後嘗試重新連線`);
        }
        clearTimeout(this.reconnectTimer);
        this.reconnectTimer = setTimeout(() => {
            this.start().catch(err => this.logger.error(`重新連線失敗: ${err?.message || err}`));
        }, delay);
    }

    async start() {
        this.reconnectTimer = null;
        if (this.stopped || this.starting || this.bot) return;
        this.starting = true;

        try {
            // Resolve SRV / IP ourselves (ask 1.1.1.1 when local DNS fails) instead of the SRV lookup built into minecraft-protocol
            const server = await resolveWithTimeout(this.options.host);
            if (this.stopped) return;
            this.logger.log(`連線到 ${server.host}:${server.port} (${server.address})`);
            const bot = mineflayer.createBot({
                ...this.options,
                // mineflayer's own error handler console.logs the whole Error, and Bun then prints the bundled code lines (long and slow); _onError prints the message instead
                logErrors: false,
                host: server.host,
                port: server.port,
                connect: client => client.setSocket(net.connect(server.port, server.address)),
            });
            this.bot = bot;

            // Handle events of the current bot only; events left over from an old connection are ignored
            const on = (event, handler) => bot.on(event, (...args) => this.bot === bot && handler(...args));
            // login fires again when Velocity/Bungee switches shard, but a chat pattern may be registered only once, or every transfer would be handled several times
            bot.once('login', () => this.bot === bot && this._addChatPatterns());
            on('login', () => this._onLogin());
            on('spawn', () => this._onSpawn());
            bot.once('spawn', () => this.bot === bot && this.say(onlineMessage('bet', APP_VERSION)));
            on('message', message => this._onMessage(message));
            on('error', err => this._onError(err));
            on('kicked', reason => this._onKicked(reason));
            on('end', reason => this._onEnd(reason));

            clearTimeout(this.startupTimer);
            this.startupTimer = setTimeout(() => {
                this.logger.warn('啟動逾時: 60 秒內未登入，將重新啟動');
                this._onEnd('restart');
            }, STARTUP_TIMEOUT);
        } catch (err) {
            this.logger.error(`建立連線失敗: ${err?.message || err}`);
            if (!this.stopped && !this.bot) this._scheduleReconnect(err?.message || '建立連線失敗');
        } finally {
            this.starting = false;
        }
    }

    // First login makes the user enter a code in the browser: the startup timeout must not interrupt the wait, or the code keeps changing
    _onMsaCode({ verification_uri, user_code, expires_in }) {
        clearTimeout(this.startupTimer);
        this.logger.warn(t('mc.login.msaCode', { uri: verification_uri, code: user_code, minutes: Math.floor(expires_in / 60) }));
    }

    _onLogin() {
        clearTimeout(this.startupTimer);
        this.logger.log(`已登入伺服器 ${this.options.host}`);
        // The chat signing key expires after about 48 h, after which the server disables chat (expired profile public key)
        // At the time Mojang recommends renewing (refreshAfter), reconnect once the bets in hand are done; the connection fetches a new key
        clearTimeout(this.keyTimer);
        // At least 10 minutes apart: with clock skew Mojang may hand back the same key, and this avoids reconnecting forever
        const currentBot = this.bot;
        const ms = Math.max(currentBot._client.profileKeys?.refreshAfter - Date.now(), 10 * 60 * 1000);
        if (Number.isFinite(ms)) {
            this.keyTimer = setTimeout(() => {
                withLock(`bet:${this.key}`, () => {
                    if (this.bot !== currentBot || this.stopped) return;
                    this.logger.warn('聊天簽章金鑰快過期，重新連線換新的');
                    this.restart();
                }).catch(err => this.logger.warn(`重連失敗: ${err?.message}`));
            }, ms);
        }
        this.emit('online', { uuid: currentBot._client.uuid, name: currentBot.username });
    }

    _onSpawn() {
        clearTimeout(this.startupTimer);
        this.reconnectAttempts = 0;
        this.stopAutoMessages ??= startAutoMessages(this);
    }

    _onMessage(message) {
        const text = message.toString();
        if (/^\[.+? -> [你您]\] debug .*$/.test(text) || text.includes('!@#$')) return;

        this.logger.info(message.toAnsi());
        if (!isNoise(text)) this.emit('console', text);
        handleTpa(text, getAdmins(), msg => this.say(msg), msg => this.logger.debug(msg));
    }

    _onError(err) {
        if (err?.message?.includes('Failed to obtain profile data')) {
            this._onEnd('無法取得帳號資料，請檢查網路狀況或確認帳號是否正確登入 Microsoft');
        } else if (!this.bot?._client?.socket) {
            // Auth errors before a socket opens do not emit 'end', so schedule a reconnect here
            this._onEnd(`登入失敗: ${err?.message ?? err}`);
        } else {
            this.logger.error(`遇到錯誤: ${err?.message}`);
        }
    }

    _onKicked(reason) {
        this.logger.warn(`被踢出伺服器: ${reason?.reason ?? reason}`);
        try { this.bot.end(reason?.reason); } catch { }
    }

    _onEnd(reason) {
        const bot = this.bot;
        if (!bot) return;
        this.bot = null;
        this.chat.clearSent();
        // On timeout / login failure the old connection may still be open; close it so the old bot can be collected
        try { bot.end(); } catch { }
        clearTimeout(this.startupTimer);
        clearTimeout(this.keyTimer);
        this.stopAutoMessages?.();
        this.stopAutoMessages = null;

        if (reason === 'stop' || this.stopped) {
            this.stopped = true;
            this.logger.warn('Bot 已停止');
            return;
        }

        this._scheduleReconnect(reason);
    }

    _addChatPatterns() {
        const handlers = {
            whisper: ([sender, command, args]) => {
                this.logger.debug(`Command received: ${command} args: ${args} from ${sender}`);
                // Games listen to this when waiting for a player reply (e.g. shooting-gate whispers 1 / 2)
                this.emit('whisper', { sender, message: `${command} ${args}`.trim() });
                executeCommand(this, sender, command, args);
            },
            playerSyncing: () => this.chat.onSyncing(),
            getEmerald: ([sender, amount]) => this._onPayment(sender, parseNumber(amount), 'emerald'),
            getCoin: ([sender, amount]) => this._onPayment(sender, parseNumber(amount), 'coin'),
        };

        for (const [name, regex] of Object.entries(PATTERNS)) {
            this.bot.addChatPattern(name, regex, { parse: true });
            if (handlers[name]) this.bot.on(`chat:${name}`, ([captures]) => handlers[name](captures));
        }
    }

    async _onPayment(sender, amount, currency) {
        try {
            this.logger.debug(`Transfer received: ${amount} ${currency} from ${sender}`);

            if (this.deposits.cancel(sender)) {
                const key = currency === 'emerald' ? 'mc.deposit.receivedEmerald' : 'mc.deposit.receivedCoin';
                this.say(t(key, { sender, amount: money(amount) }));
                return;
            }

            // The block the player stood on when transferring (and the one below it); a game can use it to pick the bet option
            const standingOn = blockUnderPlayer(this.bot, sender)?.name ?? null;
            const underStanding = blockUnderPlayer(this.bot, sender, 2)?.name ?? null;
            const result = await this.bets.place({ player: sender, amount, currency, standingOn, underStanding });
            if (result.status === 'settled') {
                this.emit('bet', result);
                // The server needs fields like betuuid / createdAt, so send the whole database row
                this.emit('sync', 'bet', BetRecord.get(result.betuuid));
            }
        } catch (err) {
            this.logger.error(`處理轉帳事件失敗: ${err?.message || err}`);
        }
    }
}

module.exports = MinecraftBot;
