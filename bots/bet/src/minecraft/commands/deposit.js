const { t } = require('../../messages/i18n');

async function execute(ctx, { sender }) {
    if (ctx.deposits.cancel(sender)) {
        ctx.say(t('mc.deposit.cancel', { sender }));
        ctx.logger.debug(`${sender} exited deposit mode`);
        return;
    }

    ctx.deposits.open(sender, 20 * 1000);
    ctx.say(t('mc.deposit.instruction', { sender }));
    ctx.logger.debug(`${sender} entered deposit mode`);
}

module.exports = {
    name: 'deposit',
    description: '存放資金到 Bot',
    aliases: ['dep', 'donate', '放入', '存入'],
    execute
};
