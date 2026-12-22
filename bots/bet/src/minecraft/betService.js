const BetRecord = require('../models/betRecord');
const { resolveUser } = require('../accountLinking/linkService');
const MinecraftDataService = require('../accountLinking/minecraftDataService');
const { withLock } = require('../database/lock');
const { t } = require('../messages/i18n');
const { money, CURRENCY_LABEL } = require('../messages/format');
const { getBalance } = require('./gameServer');
const { pickGame } = require('./games');

const DEFAULTS = require('./betDefaults');

const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

function readSettings(botConfig) {
    const settings = { redstone: botConfig?.redstone ?? null };
    for (const [key, fallback] of Object.entries(DEFAULTS)) {
        const value = Number(botConfig?.[key] ?? fallback);
        const valid = key.endsWith('odds')
            ? Number.isFinite(value) && value >= 0
            : Number.isSafeInteger(value) && value >= 1;
        settings[key] = valid ? value : fallback;
    }
    if (settings.emin > settings.emax) {
        settings.emin = DEFAULTS.emin;
        settings.emax = DEFAULTS.emax;
    }
    if (settings.cmin > settings.cmax) {
        settings.cmin = DEFAULTS.cmin;
        settings.cmax = DEFAULTS.cmax;
    }
    return settings;
}

/**
 * Bet flow, independent of the game: check amount → resolve player → check bot balance → draw → write record → pay out.
 * A failure before the draw refunds the stake; after the draw the record stays valid and PayService credits the wallet or flags it for confirmation.
 */
class BetService {
    constructor(ctx) {
        this.ctx = ctx;
    }

    /**
         * Bets of one bot are handled in order, 500 ms apart. Always resolves.
         * @param {{ player: string, amount: number, currency: 'emerald'|'coin', standingOn?: string|null, underStanding?: string|null }} bet
         * @returns {Promise<{ status: 'settled'|'refunded'|'failed', [key: string]: any }>}
         */
    place(bet) {
        return withLock(`bet:${this.ctx.key}`, async () => {
            try {
                return await this._settle(bet);
            } catch (err) {
                await this._handleFailure(bet, err);
                return { status: 'failed', stage: err.stage || 'unknown', error: err };
            } finally {
                await sleep(500);
            }
        });
    }

    async _settle(bet) {
        const { ctx } = this;
        const { player, currency } = bet;
        const amount = Number(bet.amount);
        ctx.logger.info(`準備處理任務: ${player} ${amount} ${currency}`);

        if (!Number.isFinite(amount) || amount <= 0) {
            throw Object.assign(new Error('invalid bet amount'), { code: 'invalidBetAmount' });
        }

        if (!ctx.games?.length) {
            await this._refund(player, amount, currency, 'service.betService.noLicense', 'service.betService.noLicenseRefundFailed');
            return { status: 'refunded', reason: 'noLicense' };
        }

        const botConfig = ctx.config();
        const settings = readSettings(botConfig);
        const [min, max] = currency === 'emerald' ? [settings.emin, settings.emax] : [settings.cmin, settings.cmax];
        if (amount < min || amount > max) {
            await this._refund(player, amount, currency, 'service.betService.amountOutOfRange', 'service.betService.amountOutOfRangeRefundFailed', { min: money(min), max: money(max) });
            return { status: 'refunded', reason: 'range' };
        }

        const playeruuid = await MinecraftDataService.resolveUuid(player, ctx.bot);
        if (!playeruuid) {
            ctx.logger.warn(`無法解析玩家 UUID，退回下注: ${player} ${amount} ${currency}`);
            await ctx.pay(player, amount, currency).catch(() => ctx.logger.error(`退回下注失敗 (UUID 未知): ${player} ${amount} ${currency}`));
            return { status: 'refunded', reason: 'unknownPlayer' };
        }
        const user = await resolveUser(ctx, playeruuid, player);

        const game = pickGame(bet.standingOn, ctx.games);
        const rawBonus = Number(ctx.perks(user?.discordid).bonusOdds || 0);
        const bonusOdds = Number.isFinite(rawBonus) ? rawBonus : 0;
        // Settings under [bots.<game id>] (odds etc.); the game's built-in defaults apply when unset
        const playBet = { ...bet, amount, settings, options: botConfig?.[game.id] ?? {}, bonusOdds };

        // An invalid option (e.g. standing on the wrong block) throws stage 'check', refunded in _handleFailure
        const maxPayout = game.maxPayout(playBet);
        const balance = getBalance(ctx.bot, currency);
        if (balance === null || !Number.isFinite(maxPayout) || maxPayout > balance) {
            ctx.logger.warn(`機器人餘額不足，退回下注: ${amount} ${currency} 來自: ${player} (機器人餘額: ${balance ?? '未知'}, 最多需賠付: ${maxPayout})`);
            await this._refund(player, amount, currency, 'service.betService.botNoMoney', 'service.betService.botNoMoneyRefundFailed');
            return { status: 'refunded', reason: 'botNoMoney' };
        }

        // The game announces the result itself and returns the amount to send the player (0 = loss; may be below the stake, e.g. blackjack surrender)
        const result = await game.play(ctx, playBet);
        const payout = Math.max(0, Math.floor(Number(result.payout) || 0));
        const odds = result.odds ?? Math.round(payout / amount * 100) / 100;
        const recordBonusOdds = result.bonusOdds ?? 0;
        const betuuid = BetRecord.create({
            playeruuid, bot: ctx.key, playerid: player, currency, amount,
            result: payout, odds, bonusodds: recordBonusOdds, game: game.id
        });

        // After the draw the bet is valid: save the result first, so a payment failure neither refunds the stake nor loses the record.
        let paymentStatus = payout > 0 ? 'paid' : 'none';
        if (payout > 0) {
            try {
                const payment = await ctx.pay(player, payout, currency);
                if (payment?.delivery === 'wallet') paymentStatus = 'wallet';
            } catch (err) {
                paymentStatus = err.code === 'timeout' ? 'uncertain' : 'failed';
                ctx.logger.error(`開獎後派彩失敗 (保留有效紀錄 ${betuuid}): ${player} ${payout} ${currency}: ${err.message}`);
            }
        }

        ctx.logger.debug(`Bet record done [${game.name}]: ${amount} ${currency} from ${player}, returned ${payout}`);
        return {
            status: 'settled', game: game.id, player, playeruuid, betuuid, amount, currency,
            outcome: payout > amount ? 'win' : 'lose',
            returnAmount: payout, odds, bonusOdds: recordBonusOdds, paymentStatus
        };
    }

    // Only check / click / spawn failures before the draw refund the stake; nothing refunds after the draw.
    async _handleFailure({ player, amount, currency }, err) {
        const reason = err.message;

        if (err.stage === 'pay' && err.code === 'timeout') {
            this.ctx.logger.error(`轉帳逾時: ${amount} ${currency} 給 ${player} (reason: ${reason})`);
            this.ctx.say(t('service.errorHandler.payTimeout', { target: player, amount: money(amount), currency: CURRENCY_LABEL[currency], reason }));
            return;
        }

        if (['check', 'click', 'spawn'].includes(err.stage)) {
            const [ok, failed] = ['service.errorHandler.refunded', 'service.errorHandler.refundFailed'];
            await this._refund(player, amount, currency, ok, failed, { reason });
            return;
        }

        this.ctx.logger.error(`下注處理失敗: ${amount} ${currency} 來自 ${player}: ${err?.stack || err}`);
    }

    async _refund(player, amount, currency, okKey, failedKey, vars = {}) {
        const message = { target: player, amount: money(amount), currency: CURRENCY_LABEL[currency], ...vars };
        try {
            const payment = await this.ctx.pay(player, amount, currency);
            if (payment?.delivery !== 'wallet') this.ctx.say(t(okKey, message));
            this.ctx.logger.info(`${payment?.delivery === 'wallet' ? '下注退款已存入錢包' : '已退回下注'}: ${player} ${amount} ${currency} (${okKey})`);
        } catch (err) {
            this.ctx.say(t(failedKey, message));
            this.ctx.logger.error(`退回下注失敗: ${player} ${amount} ${currency} (${okKey}): ${err.message}`);
        }
    }
}

module.exports = BetService;
