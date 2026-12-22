const { t } = require('../../messages/i18n');
const { money } = require('../../messages/format');

async function execute(ctx, { sender, command, args }) {
    const [target, amount] = String(args || '').trim().split(/\s+/);
    if (!target || !amount) {
        ctx.say(t('mc.cpay.usage', { sender, command }));
        return;
    }

    try {
        const payment = await ctx.pay(target, amount, 'coin');
        ctx.say(payment?.delivery === 'wallet'
            ? `/m ${sender} ${target} 的 ${money(amount)} 村民錠已轉入錢包`
            : t('mc.cpay.success', { sender, amount: money(amount), target }));
    } catch (err) {
        ctx.say(t('mc.cpay.failed', { sender, error: err.message || t('common.unknownError') }));
    }
}

module.exports = {
    name: 'cpay',
    description: '轉帳村民錠給其他玩家',
    aliases: [],
    requireAdmin: true,
    execute
};
