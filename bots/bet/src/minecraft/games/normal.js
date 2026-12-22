// Plain bet: click redstone dust, the dropper spits white wool = win, black wool = loss
const Decimal = require('decimal.js');
const { t } = require('../../messages/i18n');
const { money, CURRENCY_LABEL, clock } = require('../../messages/format');
const { stageError, pressRedstone, waitItemSpawn } = require('../world');

// The plain bet's odds sit at the top level of the bot config (eodds / codds), plus the rank bonus
function totalOdds(bet) {
    const rawOdds = Number(bet.currency === 'emerald' ? bet.settings.eodds : bet.settings.codds);
    const odds = Number.isFinite(rawOdds) && rawOdds >= 0 ? rawOdds : 0;
    const rawBonus = Number(bet.bonusOdds || 0);
    const bonus = Number.isFinite(rawBonus) ? rawBonus : 0;
    return { odds, total: Decimal.max(0, new Decimal(odds).plus(bonus)) };
}

module.exports = {
    id: 'normal',
    name: '對賭',

    maxPayout(bet) {
        return totalOdds(bet).total.times(bet.amount).floor().toNumber();
    },

    async play(ctx, bet) {
        const bot = ctx.bot;
        const items = require('minecraft-data')(bot.version).itemsByName;
        const controller = new AbortController();

        // Listen before clicking: the first bet's result can arrive before the activateBlock promise
        const result = waitItemSpawn(bot, {
            [items.white_wool.id]: 'win',
            [items.black_wool.id]: 'lose'
        }, 5000, controller.signal);
        result.catch(() => {});

        // activateBlock may never resolve after a disconnect, so once the result (including timeout / disconnect) is out, stop waiting for the click
        const clickError = await Promise.race([
            pressRedstone(bot, bet.settings.redstone).then(() => null, err => err),
            result.then(() => null, () => null),
        ]);
        if (clickError) {
            controller.abort();
            throw stageError('click', clickError.message, clickError.code);
        }

        let outcome;
        try {
            outcome = await result;
        } catch (reason) {
            throw reason === 'timeout'
                ? stageError('spawn', t('service.betService.spawnTimeout'), 'spawnTimeout')
                : stageError('spawn', t('service.betService.spawnFailed', { reason }), 'spawnError');
        }

        const { odds, total } = totalOdds(bet);
        const won = outcome === 'win';
        const payout = won ? total.times(bet.amount).floor().toNumber() : 0;
        const coin = bet.currency === 'coin';
        ctx.say(won
            ? t(coin ? 'service.betService.cwinCommand' : 'service.betService.ewinCommand', {
                time: clock(), target: bet.player, payout: money(payout), currency: CURRENCY_LABEL[bet.currency], odds: total.toFixed(2)
            })
            : t(coin ? 'service.betService.closeCommand' : 'service.betService.eloseCommand', {
                time: clock(), target: bet.player, amount: money(bet.amount), currency: CURRENCY_LABEL[bet.currency]
            }));

        return { payout, odds, bonusOdds: bet.bonusOdds || 0 };
    }
};
