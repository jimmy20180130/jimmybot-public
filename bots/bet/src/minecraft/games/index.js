/**
 * Game registry. Adding a game = add a file in this folder + add it to the array below.
 *
 * Game module format:
 *   id      code used by the key license; the game's own settings live in [bots.<id>]
 *   name    display name
 *   blocks  (optional) in auto mode, a player standing on one of these blocks when betting gets this game, e.g. ['moss_block']
 *   maxPayout(bet) => number   the most this bet may pay out (used to check the bot balance); throws stage 'check' for an invalid option
 *   play(ctx, bet) => { payout, odds?, bonusOdds? }
 *     ctx: MinecraftBot (ctx.bot / ctx.say / ctx.pay / ctx.logger / ctx.config() / ctx.on('whisper'))
 *     bet: { player, amount, currency, standingOn, underStanding, settings, options, bonusOdds }
 *     The game announces the result itself and returns the amount to send the player (0 = loss); BetService handles payout and records
 *     On failure throw an Error with error.stage = 'check' | 'click' | 'spawn' → the stake is refunded automatically
 *
 * Explicit require instead of scanning the folder, so bun build --compile can bundle it.
 * Only local game code lives here; setGames() in ../bot.js decides which games take bets.
 */
const GAMES = [require('./normal')];

/**
 * The key decides the games. `games` holds licensed games only; an empty array means betting is closed for now.
 * Pick an extra game that has blocks by the block under the player; with no match it is the first extra game; with only normal, the plain bet game is chosen.
 * @param {string|null} standingOn block name, e.g. 'moss_block'
 * @param {object[]} [games]
 */
function pickGame(standingOn, games = []) {
    const extras = games.filter(game => game.id !== 'normal');
    return extras.find(game => standingOn && game.blocks?.includes(standingOn)) || extras[0] || games[0];
}

module.exports = { GAMES, pickGame };
