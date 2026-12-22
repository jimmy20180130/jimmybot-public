const { t } = require('../../messages/i18n');

async function execute(ctx, { sender }) {
    ctx.say(t('mc.stop.notice', { sender }));
    setTimeout(() => ctx.stop(), 5000);
}

module.exports = {
    name: 'stop',
    description: '停止 Bot',
    aliases: ['停止'],
    requireAdmin: true,
    execute
};
