const { t } = require('../../messages/i18n');
const { money } = require('../../messages/format');
const { getBalance } = require('../gameServer');

function balanceSummary(ctx) {
    const format = currency => {
        const balance = getBalance(ctx.bot, currency);
        return balance === null ? t('mc.money.unavailable') : money(balance);
    };
    return { emerald: format('emerald'), coin: format('coin') };
}

async function execute(ctx, { sender }) {
    const { emerald, coin } = balanceSummary(ctx);
    ctx.say(t('mc.money.summary', { sender, emerald, coin }));
    ctx.logger.debug(`${sender} checked balance: ${emerald} emerald, ${coin} coin`);
}

module.exports = {
    name: 'money',
    description: '查看目前 Bot 的餘額 (支援廢土伺服器)',
    aliases: ['bal'],
    requireAdmin: true,
    balanceSummary,
    execute
};
