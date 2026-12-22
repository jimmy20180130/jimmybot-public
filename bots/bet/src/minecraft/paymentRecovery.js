const PlayerStats = require('../models/playerStats');
const User = require('../models/user');
const MinecraftDataService = require('../accountLinking/minecraftDataService');
const { resolveUser } = require('../accountLinking/linkService');
const { money, CURRENCY_LABEL } = require('../messages/format');
const { t } = require('../messages/i18n');

// Only an explicit server rejection, or a command certainly not sent yet, may be credited to the wallet.
// Unknown exceptions, disconnects and timeouts may already have paid, so they are never credited automatically.
const DEFINITE_FAILURES = new Set([
    'epayNoMoney', 'epayNotSamePlace', 'epayNegative', 'epayProcessing',
    'cpayDifferentName', 'cpayNoMoney', 'generalCannotSend', 'dataBusy', 'offline', 'playerSyncing'
]);

async function recoverPayment(ctx, target, amount, currency, err) {
    let user = User.getByPlayerId(target);
    let playeruuid = user?.playeruuid;
    try {
        playeruuid ||= await MinecraftDataService.resolveUuid(target, ctx.bot);
        if (playeruuid) user = await resolveUser(ctx, playeruuid, target);
    } catch (lookupError) {
        ctx.logger.warn(`付款通知查詢玩家失敗: ${target}: ${lookupError.message}`);
        // A temporary central-link failure must not affect the resolved UUID or the local wallet.
        if (playeruuid) {
            User.create({ playeruuid, playerid: target });
            user = User.getByUuid(playeruuid);
        }
    }

    const definite = err.code !== 'timeout' && (DEFINITE_FAILURES.has(err.code) || err.definitelyNotSent === true);
    let credited = false;
    if (definite && playeruuid) {
        try {
            PlayerStats.updateWallet(playeruuid, ctx.key, currency === 'emerald'
                ? { eChange: amount } : { cChange: amount });
            credited = true;
        } catch (creditError) {
            ctx.logger.error(`付款補入錢包失敗: ${target} ${amount} ${currency}: ${creditError.message}`);
        }
    }

    const key = credited ? 'walletCredited' : definite ? 'walletCreditFailed' : 'paymentUncertain';
    const message = t(`service.payment.${key}`, {
        bot: ctx.key, target, amount: money(amount), currency: CURRENCY_LABEL[currency], reason: err.message
    });
    // A notification / sync failure must not change the finished credit, so the caller never refunds again.
    try {
        if (credited) ctx.emit('sync', 'wallet', PlayerStats.get(playeruuid, ctx.key));
    } catch (syncError) { ctx.logger.warn(`錢包同步失敗: ${syncError.message}`); }
    try { await ctx.say(`/m ${target} ${message}`); }
    catch (notifyError) { ctx.logger.warn(`遊戲付款通知失敗: ${notifyError.message}`); }
    try { ctx.emit('paymentNotification', { discordId: user?.discordid, target, message }); }
    catch (notifyError) { ctx.logger.warn(`Discord 付款通知失敗: ${notifyError.message}`); }

    if (credited) {
        ctx.logger.info(`付款已轉入錢包: ${target} ${amount} ${currency} (${err.code || err.message})`);
        return { success: true, delivery: 'wallet', target, amount, currency };
    }
    // Later steps must also treat an unknown payment state as a timeout, which stops automatic refund / retry.
    if (!definite) err.code = 'timeout';
    throw err;
}

module.exports = { recoverPayment };
