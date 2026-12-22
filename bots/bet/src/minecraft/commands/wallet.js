const PlayerStats = require('../../models/playerStats');
const { t } = require('../../messages/i18n');
const { withLock } = require('../../database/lock');

const WALLETS = [
    { column: 'emerald', currency: 'emerald', change: 'eChange', failKey: 'mc.wallet.emeraldFailed' },
    { column: 'coin', currency: 'coin', change: 'cChange', failKey: 'mc.wallet.coinFailed' },
];

async function execute(ctx, { sender, playeruuid }) {
    return withLock(`money:${ctx.key}:${playeruuid}`, async () => {
        const stats = PlayerStats.get(playeruuid, ctx.key);
        const pending = WALLETS.filter(w => (stats?.[w.column] || 0) > 0);

        if (pending.length === 0) {
            ctx.say(t('mc.wallet.noBalance', { sender }));
            return;
        }

        for (const { column, currency, change, failKey } of pending) {
            const amount = stats[column];
            PlayerStats.updateWallet(playeruuid, ctx.key, { [change]: -amount });
            try {
                await ctx.pay(sender, amount, currency);
                ctx.logger.debug(`${sender} claimed ${amount} ${currency}`);
            } catch (err) {
                // Not topped up automatically, to avoid claiming twice
                if (err.code !== 'timeout') PlayerStats.updateWallet(playeruuid, ctx.key, { [change]: amount });
                const error = err.code === 'timeout' ? `${err.message}，結果不確定，請聯絡管理員` : (err.message || t('common.unknownError'));
                ctx.say(t(failKey, { sender, error }));
                ctx.logger.error(`${sender} 領取 ${currency} 失敗: ${error}`);
            }
        }

        ctx.emit('sync', 'wallet', PlayerStats.get(playeruuid, ctx.key));
    });
}

module.exports = {
    name: 'wallet',
    description: '領取錢包內的餘額',
    aliases: ['領錢', '領取'],
    execute
};
