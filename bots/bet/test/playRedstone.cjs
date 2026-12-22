// Clicking redstone does not turn the head, play returns to the warp point (run in the bet folder: bun test/playRedstone.cjs)
const assert = require('node:assert/strict');
const EventEmitter = require('node:events');
const { Vec3 } = require('vec3');
const { pressRedstone } = require('../src/minecraft/world');
const play = require('../src/minecraft/commands/play');

(async () => {
    // mineflayer's activateBlock first calls this.lookAt; the click must not really turn the head, and it is restored afterwards
    const bot = new EventEmitter();
    let turned = 0, clicked = 0;
    const realLookAt = async () => { turned++; };
    bot.lookAt = realLookAt;
    bot.activateBlock = async () => { await bot.lookAt(new Vec3(0, 0, 0)); clicked++; };
    bot.blockAt = () => ({ name: 'redstone_wire', position: new Vec3(1, 2, 3) });
    await Promise.all([pressRedstone(bot, [1, 2, 3]), pressRedstone(bot, [1, 2, 3])]); // Two at once
    assert.equal(clicked, 2);
    assert.equal(turned, 0);
    assert.equal(bot.lookAt, realLookAt);
    console.log('PASS redstone-click-does-not-turn-head');

    // play: sends the configured warp; once the server moves the bot it counts as arrived, then one line is replied to the player
    const said = [];
    const me = new EventEmitter();
    me.entity = { position: new Vec3(100, 64, 100) };
    me.waitForChunksToLoad = async () => {};
    const ctx = {
        key: 'betbot', bot: me, logger: { info() {}, warn() {} },
        config: () => ({ warp: 'jimmybet' }),
        say: msg => {
            said.push(msg);
            if (msg === '/warp jimmybet') setTimeout(() => { me.entity.position = new Vec3(0, 64, 0); me.emit('forcedMove'); }, 50);
        },
    };
    await play.execute(ctx, { sender: 'Alice' });
    assert.deepEqual(said, ['/warp jimmybet', '/m Alice 已回到站位，可以下注了']);
    await play.execute(ctx, { sender: 'Bob' });
    assert.equal(said.at(-1), '/m Bob 剛回過站位，請稍後再試');
    await play.execute({ ...ctx, key: 'other', config: () => ({}) }, { sender: 'Bob' });
    assert.equal(said.at(-1), '/m Bob 這隻 Bot 還沒設定 warp 點');
    console.log('PASS play-warps-back-with-cooldown');
    console.log('RESULT 2 passed, 0 failed');
})().catch(err => { console.error(err); process.exit(1); });
