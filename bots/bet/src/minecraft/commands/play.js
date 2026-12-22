// play: whisper the bot "play" and it returns to its own spot with the configured warp (use it when the bot was pushed away, switched shard or reconnected and is no longer at the machine)
const { warpTo } = require('../gameServer');
const { withLock } = require('../../database/lock');
const { t } = require('../../messages/i18n');

const COOLDOWN_MS = 30_000; // Every bot, whoever calls
const lastAt = new Map();

// The setting may be a warp name (jimmybet) or a whole command (/warp jimmybet)
const warpCommand = warp => (String(warp).trim().startsWith('/') ? String(warp).trim() : `/warp ${String(warp).trim()}`);

async function execute(ctx, { sender }) {
    const warp = ctx.config()?.warp;
    if (!warp) return ctx.say(t('mc.play.noWarp', { sender }));
    if (Date.now() - (lastAt.get(ctx.key) ?? 0) < COOLDOWN_MS) return ctx.say(t('mc.play.cooldown', { sender }));
    lastAt.set(ctx.key, Date.now());
    // Leave only after the bets in hand are settled, or a game could be teleported away halfway through clicking redstone
    await withLock(`bet:${ctx.key}`, async () => {
        const bot = ctx.bot;
        if (!bot) return;
        const arrived = await warpTo(bot, warpCommand(warp), { say: ctx.say.bind(ctx), logger: ctx.logger, isConnected: () => bot === ctx.bot });
        if (arrived === null) return; // Disconnected on the way: no reply needed
        ctx.say(t(arrived ? 'mc.play.arrived' : 'mc.play.failed', { sender }));
    });
}

module.exports = {
    name: 'play',
    description: '回到站位 (設定的 warp)',
    aliases: ['回來'],
    execute,
};
