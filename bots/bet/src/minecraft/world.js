const { Vec3 } = require('vec3');
const { t } = require('../messages/i18n');

// Games throw this on failure; BetService decides from stage whether to refund ('check' | 'click' | 'spawn' refund the stake)
const stageError = (stage, message, code) => Object.assign(new Error(message), { stage, code });

/**
 * The block under a player. null when the player is out of view distance / the chunk is not loaded.
 * Standing on a carpet, slab or other less-than-full block puts the feet coordinate inside that block, so the block at the feet is checked first.
 * shortcut: only the player's centre point is checked; hanging over a block edge yields the block below the air, scan the four hitbox corners if that matters.
 * @param {import('mineflayer').Bot} bot
 * @param {string} playerName
 * @param {number} depth 1 = under the feet, 2 = one further down
 */
function blockUnderPlayer(bot, playerName, depth = 1) {
    const position = bot?.players?.[playerName]?.entity?.position;
    if (!position) return null;

    const feet = position.floored();
    const atFeet = bot.blockAt(feet);
    const floorY = atFeet && atFeet.boundingBox === 'block' ? feet.y : feet.y - 1;
    return bot.blockAt(new Vec3(feet.x, floorY - (depth - 1), feet.z));
}

/**
 * Coordinates of matching blocks within maxDistance of the bot, nearest first.
 * mineflayer findBlocks only scans chunk sections (16×16×16) inside an "octahedron" around the bot, so diagonal sections are missed:
 * with the bot at a chunk corner, blocks two or three away may not be found. So widen the range until diagonal sections are scanned too, then filter by distance ourselves.
 */
function findNearby(bot, matching, maxDistance, count) {
    if (!bot?.entity?.position) return [];
    const point = bot.entity.position.floored();
    const search = 48 * Math.ceil(maxDistance / 16) - 8; // Each axis may span up to n chunk sections → the octahedron must reach 3n
    return bot.findBlocks({ matching, maxDistance: search, count: Infinity })
        .filter(pos => pos.distanceTo(point) <= maxDistance)
        .slice(0, count);
}

const noTurn = async () => {};
// Reference-count concurrent clicks per bot so an earlier click never restores lookAt while another is still active
const lookAtGuards = new WeakMap();

// Click redstone dust: use the configured coordinates ([x, y, z] or Vec3) if present, otherwise look for redstone dust within 4 blocks
async function pressRedstone(bot, position = null) {
    const at = Array.isArray(position) ? new Vec3(...position) : position;
    let block = at && bot.blockAt(at);
    if (!block) {
        const [nearest] = findNearby(bot, block => block.name === 'redstone_wire', 4, 1);
        block = nearest && bot.blockAt(nearest);
    }

    if (!block) {
        throw Object.assign(new Error(t('service.betService.redstoneNotFound')), { code: 'redstoneNotFound' });
    }

    // Without claim permission activateBlock still succeeds and the server only replies "[領地] 您沒有 xxx 的許可...": wait a moment after the click and treat that reply as a failed click (refunded)
    // shortcut: fixed 1 s wait, so a game that awaits pressRedstone is 1 s slower per bet; stop waiting once the game shows its result if it needs to be faster
    let onDenied;
    let waitTimer;
    const denied = new Promise((_resolve, reject) => {
        onDenied = () => reject(Object.assign(new Error(t('service.betService.noPermission')), { code: 'noPermission' }));
        bot.on('chat:noPermission', onDenied);
    });
    denied.catch(() => {}); // It may arrive before activateBlock has resolved

    try {
        // mineflayer's activateBlock first lookAt's the redstone (players see the bot turn its head): during the click swap lookAt for a no-op so only the click packet is sent
        let guard = lookAtGuards.get(bot);
        if (!guard) {
            guard = { original: bot.lookAt, count: 0 };
            lookAtGuards.set(bot, guard);
            bot.lookAt = noTurn;
        }
        guard.count++;
        try {
            await bot.activateBlock(block);
        } catch (err) {
            throw Object.assign(new Error(t('service.betService.unsupportedVersion', { reason: err.message })), { code: 'unsupportedVersion' });
        } finally {
            guard.count--;
            if (guard.count === 0) {
                bot.lookAt = guard.original;
                lookAtGuards.delete(bot);
            }
        }
        await Promise.race([denied, new Promise(resolve => { waitTimer = setTimeout(resolve, 1000); })]);
    } finally {
        clearTimeout(waitTimer);
        bot.removeListener('chat:noPermission', onDenied);
    }
}

/**
 * Machine layout: parts (hopper, redstone dust, note block...) sit directly above a "marker terracotta" and the bot finds them itself, so no coordinates are needed.
 * Returns a query function: part('hopper') → all hopper coordinates; part('note_block', 'gold_block') → note blocks with gold block on top.
 * @param {string} marker the terracotta this machine uses, e.g. 'yellow_terracotta'
 */
function findMachine(bot, marker, maxDistance = 16) {
    const parts = findNearby(bot, block => block.name === marker, maxDistance, 64)
        .map(pos => ({ part: bot.blockAt(pos.offset(0, 1, 0)), top: bot.blockAt(pos.offset(0, 2, 0)) }))
        .filter(({ part }) => part && part.name !== 'air');

    return (name, top = null) => parts
        .filter(p => p.part.name === name && (!top || p.top?.name === top))
        .map(p => p.part.position);
}

/**
 * Wait for given items to be spat out (entity_metadata carrying the item) and return the mapped value.
 * Rejects with 'timeout' | 'disconnected' | 'cancelled' on failure.
 * Must be called before pressRedstone: the result can arrive before the activateBlock promise.
 * @param {Object.<number, any>} itemMap item ID → return value
 */
function waitItemSpawn(bot, itemMap, timeout = 10000, signal = null) {
    if (signal?.aborted) return Promise.reject('cancelled');
    if (!bot?._client) return Promise.reject('disconnected');
    return new Promise((resolve, reject) => {
        let done = false;
        let timer = null;
        const cleanup = () => {
            clearTimeout(timer);
            bot._client.removeListener('entity_metadata', onMetadata);
            bot.removeListener('end', onEnd);
            signal?.removeEventListener('abort', onAbort);
        };
        const fail = reason => { if (done) return; done = true; cleanup(); reject(reason); };
        const onEnd = () => fail('disconnected');
        const onAbort = () => fail('cancelled');
        // entity_metadata is shared by all entities; ignore unrelated metadata
        const onMetadata = packet => {
            for (const entry of packet?.metadata || []) {
                const item = entry?.value;
                if (!item || item.present === false || item.itemCount === 0) continue;
                if (!Number.isInteger(item.itemId) || !Object.hasOwn(itemMap, item.itemId)) continue;
                if (done) return;
                done = true;
                cleanup();
                resolve(itemMap[item.itemId]);
                return;
            }
        };

        bot._client.on('entity_metadata', onMetadata);
        bot.on('end', onEnd);
        signal?.addEventListener('abort', onAbort, { once: true });
        timer = setTimeout(() => fail('timeout'), timeout);
    });
}

module.exports = { stageError, blockUnderPlayer, pressRedstone, findMachine, waitItemSpawn };
