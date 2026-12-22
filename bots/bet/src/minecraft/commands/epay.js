const { t } = require('../../messages/i18n');
const { money } = require('../../messages/format');

async function execute(ctx, { sender, command, args }) {
    const [target, amount] = String(args || '').trim().split(/\s+/);
    if (!target || !amount) {
        ctx.say(t('mc.epay.usage', { sender, command }));
        return;
    }

    try {
        const payment = await ctx.pay(target, amount, 'emerald');
        ctx.say(payment?.delivery === 'wallet'
            ? `/m ${sender} ${target} 的 ${money(amount)} 綠寶石已轉入錢包`
            : t('mc.epay.success', { sender, amount: money(amount), target }));
    } catch (err) {
        ctx.say(t('mc.epay.failed', { sender, error: err.message || t('common.unknownError') }));
    }
}

module.exports = {
    name: 'epay',
    description: '轉帳綠寶石給其他玩家',
    aliases: ['pay'],
    requireAdmin: true,
    execute
};
