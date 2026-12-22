const { t } = require('../../messages/i18n');

async function execute(ctx, { sender }) {
    ctx.say(t('mc.restart.notice', { sender }));
    setTimeout(() => ctx.restart(), 5000);
}

module.exports = {
    name: 'restart',
    description: '重新啟動 Bot',
    aliases: ['reload', '重新啟動'],
    requireAdmin: true,
    execute
};
