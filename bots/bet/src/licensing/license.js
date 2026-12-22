// Public build: no license panel. Same interface as the real licensing/license.js, so index.js runs unchanged with the free game list and no sync.
const EventEmitter = require('node:events');
const [normalGame] = require('../minecraft/games').GAMES;

class License extends EventEmitter {
    constructor({ botConfig }) {
        super();
        this.botConfig = botConfig;
    }

    async start() { return [normalGame]; }
    send() {}
    sendConsole() { return false; }
    async link() { return null; }
}

module.exports = { License, fetchManifest: async () => null };
