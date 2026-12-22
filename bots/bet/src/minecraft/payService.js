const { withLock } = require('../database/lock');
const { PAY_ERRORS, parseNumber } = require('./gameServer');
const { recoverPayment } = require('./paymentRecovery');
const { SYNC_WAIT, SYNC_RETRIES } = require('./chat');

const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

const EVENTS = {
    emerald: { success: 'epaySuccess', failures: ['epayNoMoney', 'epayNotSamePlace', 'epayNegative', 'generalCannotSend', 'epayProcessing', 'dataBusy'] },
    coin: { success: 'cpaySuccess', failures: ['cpayDifferentName', 'cpayNoMoney', 'generalCannotSend', 'dataBusy'] },
};

const payError = (message, code, raw = '') => Object.assign(new Error(message), { code, raw });

// The success message must match this transfer, so another transfer's message is not counted
function isOwnSuccess(currency, matches, target, amount) {
    const captures = Array.isArray(matches?.[0]) ? matches[0] : matches;
    if (!Array.isArray(captures) || parseNumber(captures[0]) !== Number(amount)) return false;
    return currency !== 'emerald'
        || String(captures[1] || '').trim().toLowerCase() === String(target || '').trim().toLowerCase();
}

function transfer(ctx, target, amount, currency) {
    const events = EVENTS[currency];
    if (!events) return Promise.reject(payError(`unsupported currency: ${currency}`, 'unsupportedCurrency'));

    const bot = ctx.bot;
    if (!bot) return Promise.reject(payError('Minecraft Bot 尚未連線', 'offline'));

    const command = currency === 'emerald' ? `/pay ${target} ${amount}` : `/cointrans ${target} ${amount}`;
    return new Promise((resolve, reject) => {
        let done = false;
        let timer = null;
        let retryTimer = null;
        let attempt = 0;         // +1 for every resend after a "syncing" rejection; a confirmation step still queued from the previous attempt is then dropped
        let waitingRetry = false; // Rejected and waiting to resend: nothing was transferred in the meantime
        const handlers = {};

        const finish = (error) => {
            if (done) return;
            done = true;
            clearTimeout(timer);
            clearTimeout(retryTimer);
            for (const [name, handler] of Object.entries(handlers)) bot.removeListener(`chat:${name}`, handler);
            bot.removeListener('end', onEnd);
            ctx.off?.('commandSyncing', onSyncing);
            error ? reject(error) : resolve({ success: true, target, amount, currency });
        };
        const arm = ms => {
            clearTimeout(timer);
            if (done) return;
            timer = setTimeout(() => finish(payError('轉帳逾時', 'timeout')), ms);
        };
        // After a disconnect waitForTicks never resolves, and without handling it the pay lock would hang the whole bot.
        // Unknown whether the money was transferred, so treat it like a timeout (no automatic refund); only while waiting to resend (the last attempt was rejected) is it certain nothing was sent
        const onEnd = () => !done && finish(waitingRetry
            ? Object.assign(payError('轉帳途中斷線 (伺服器還在同步人物資料，沒有轉出去)', 'playerSyncing'), { definitelyNotSent: true })
            : payError('轉帳途中斷線', 'timeout'));
        bot.once('end', onEnd);

        // The server answered "正在同步人物資料中" = this command did not run: wait SYNC_WAIT, then redo the whole transfer (ChatQueue pauses for the same time)
        const onSyncing = (message) => {
            if (done || message !== command) return;
            attempt++;
            if (attempt > SYNC_RETRIES) return finish(payError(PAY_ERRORS.playerSyncing, 'playerSyncing'));
            waitingRetry = true;
            ctx.logger.warn(`伺服器正在同步人物資料，${SYNC_WAIT / 1000} 秒後重新轉帳 (第 ${attempt} 次): ${target} ${amount} ${currency}`);
            arm(SYNC_WAIT + 30000);
            clearTimeout(retryTimer);
            retryTimer = setTimeout(() => !done && run(), SYNC_WAIT);
        };
        ctx.on?.('commandSyncing', onSyncing);

        handlers[events.success] = (matches) => {
            if (done) return;
            if (!isOwnSuccess(currency, matches, target, amount)) {
                ctx.logger.warn(`忽略不符合目前轉帳的成功訊息: expected=${target}/${amount}/${currency}`);
                return;
            }
            finish();
        };
        for (const name of events.failures) {
            handlers[name] = (matches) => !done && finish(payError(PAY_ERRORS[name] || '未知錯誤', name, matches?.[0] || matches));
        }
        for (const [name, handler] of Object.entries(handlers)) bot.on(`chat:${name}`, handler);

        const sendCommand = async message => {
            if (done) return;
            // Do not let ChatQueue resend on its own (onSyncing above handles it); anything still queued after finish is not sent
            const result = await ctx.say(message, { retryOnSync: false, isCancelled: () => done });
            if (done) return result;
            if (result?.success === false) {
                if (result.error?.definitelyNotSent === true) throw result.error;
                // ChatQueue may throw after bot.chat has already sent, so the outcome is still unknown.
                throw payError(result.error?.message || '無法送出付款指令', 'timeout');
            }
            arm(10000); // A result must arrive within 10 s of sending (time queued for the server sync does not count)
            return result;
        };
        const run = () => {
            const mine = attempt;
            waitingRetry = false;
            const send = currency === 'emerald'
                ? sendCommand(command)
                : sendCommand(command).then(() => {
                    if (!done) return bot.waitForTicks(30);
                }).then(() => !done && mine === attempt && sendCommand(target));
            send.catch(err => !done && finish(err instanceof Error ? err : new Error(String(err))));
        };
        // Timed from the start of the payment so a stuck coin confirmation step also releases the lock; time queued for the server sync is bounded by this
        arm(SYNC_WAIT + 30000);
        run();
    });
}

/**
 * Transfers of one bot run in order, 500 ms apart.
 * When certainly unpaid, the amount is credited to the wallet and it resolves { success: true, delivery: 'wallet', ... }.
 * It rejects only on timeout / unknown outcome or a failed wallet credit; a timeout must never be retried automatically.
 */
function pay(ctx, target, amount, currency = 'emerald') {
    amount = Number(amount);
    if (!EVENTS[currency] || !/^\w{1,16}$/.test(target || '') || !Number.isFinite(amount) || amount <= 0) {
        return Promise.reject(payError('無效的轉帳對象，金額或貨幣', 'invalidPayment'));
    }
    return withLock(`pay:${ctx.key}`, async () => {
        ctx.logger.info(`準備處理轉帳: ${target} ${amount} ${currency}`);
        try {
            return await transfer(ctx, target, amount, currency);
        } catch (err) {
            ctx.logger.error(`轉帳失敗: ${err.message}`);
            return await recoverPayment(ctx, target, amount, currency, err);
        } finally {
            await sleep(500);
        }
    });
}

module.exports = { pay };
