const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

// The server answers "[系統] 正在同步人物資料中 ... 請稍候" (just logged in / switched shard) and rejects every command meanwhile
const SYNC_WAIT = 60000;   // How long the whole queue pauses before resending
const SYNC_RETRIES = 3;    // Maximum resends of one command
const SYNC_WINDOW = 5000;  // How long after sending a command a rejection still counts as its own

/**
 * All outgoing chat is queued, 1 s apart, so the server does not block it.
 * say() always resolves: { success: true } or { success: false, error }
 * opts.retryOnSync = false: do not resend automatically when rejected with "正在同步人物資料" (transfers handle it themselves, see PayService)
 * opts.isCancelled(): returning true when its turn comes means it is not sent (resolves definitelyNotSent)
 */
class ChatQueue {
    constructor(ctx) {
        this.ctx = ctx;
        this.queue = [];
        this.running = false;
        this.pausedUntil = 0;
        this.sent = []; // Commands sent recently that have not yet been matched to a "syncing" rejection (first sent is matched first)
        this.syncWait = SYNC_WAIT; // Tests shorten it
    }

    say(message, opts = {}) {
        return new Promise(resolve => {
            this.queue.push({ message, resolve, opts, tries: 0 });
            this._drain();
        });
    }

    /** Something is queued, or the queue is waiting for the server sync to finish */
    busy() {
        return this.queue.length > 0 || this.pausedUntil > Date.now();
    }

    /** Drop tracked commands after disconnect so a new session's sync notice never matches an old command */
    clearSent() {
        this.sent = [];
    }

    /** The server said "正在同步人物資料中": pause the whole queue for SYNC_WAIT and put the rejected command back at the front to resend */
    onSyncing() {
        const now = Date.now();
        this.pausedUntil = now + this.syncWait;
        this.sent = this.sent.filter(c => SYNC_WINDOW > now - c.at);
        const refused = this.sent.shift();
        if (!refused) {
            this.ctx.logger.warn(`伺服器正在同步人物資料，${this.syncWait / 1000} 秒內先不送訊息`);
            return;
        }
        this.ctx.emit('commandSyncing', refused.message);
        if (refused.opts.retryOnSync === false) return;
        if (refused.tries >= SYNC_RETRIES) {
            this.ctx.logger.warn(`伺服器一直在同步人物資料，放棄重送: ${refused.message}`);
            return;
        }
        this.ctx.logger.warn(`伺服器正在同步人物資料，${this.syncWait / 1000} 秒後重送: ${refused.message}`);
        this.queue.unshift({ ...refused, tries: refused.tries + 1, resolve: () => {} }); // The original say() already resolved
        this._drain();
    }

    async _drain() {
        if (this.running) return;
        this.running = true;

        while (this.queue.length > 0) {
            const wait = this.pausedUntil - Date.now();
            if (wait > 0) {
                await sleep(wait); // Another rejection while waiting extends the pause; loop back and re-check
                continue;
            }
            const item = this.queue.shift();
            const { message, resolve, opts } = item;
            const bot = this.ctx.bot;

            if (opts.isCancelled?.()) {
                resolve({ success: false, error: Object.assign(new Error('已取消'), { code: 'cancelled', definitelyNotSent: true }) });
                continue;
            }
            if (!bot) {
                resolve({ success: false, error: Object.assign(new Error('Minecraft Bot 尚未連線'), { code: 'offline', definitelyNotSent: true }) });
                continue;
            }

            try {
                bot.chat(message);
                if (message.startsWith('/')) {
                    const now = Date.now();
                    this.sent = this.sent.filter(c => SYNC_WINDOW > now - c.at);
                    this.sent.push({ ...item, at: now });
                }
                resolve({ success: true });
                this.ctx.emit('console', message);
                await sleep(1000);
            } catch (error) {
                this.ctx.logger.error(`發送訊息失敗: ${message}，錯誤: ${error?.message}`);
                resolve({ success: false, error });
            }
        }

        this.running = false;
    }
}

function readAutoMessages(botConfig) {
    return (Array.isArray(botConfig?.autoMessages) ? botConfig.autoMessages : [])
        .map(entry => ({
            message: typeof entry?.message === 'string' ? entry.message.trim() : '',
            waitSeconds: Number(entry?.waitSeconds)
        }))
        .filter(entry => entry.message && Number.isFinite(entry.waitSeconds) && entry.waitSeconds >= 1);
}

/**
 * Advertise on the schedule of [[bots.autoMessages]] in the config: send one round on login, then every 30 s check whether the config changed and reschedule if so (without sending right away).
 * When the time comes and the chat queue still has messages, skip this round, so ads never pile up and slow down bet replies.
 * @returns {() => void} stop
 */
function startAutoMessages(ctx) {
    let timers = [];
    let signature = '';

    const refresh = (online = false) => {
        const messages = readAutoMessages(ctx.config());
        const next = JSON.stringify(messages);
        if (next === signature) return;

        signature = next;
        timers.forEach(clearInterval);
        timers = messages.map(({ message, waitSeconds }) => {
            if (online) ctx.say(message);
            return setInterval(() => ctx.chat.busy() || ctx.say(message), Math.max(1000, waitSeconds * 1000));
        });
    };

    refresh(true);
    const watcher = setInterval(refresh, 30000);

    return () => {
        clearInterval(watcher);
        timers.forEach(clearInterval);
    };
}

module.exports = { ChatQueue, startAutoMessages, SYNC_WAIT, SYNC_RETRIES };
