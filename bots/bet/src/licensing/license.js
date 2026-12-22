// Public build: no license panel. Same interface as the real licensing/license.js, so index.js runs unchanged with the free game list, no sync, and GitHub releases as the version info.
const EventEmitter = require('node:events');
const { fetchManifest } = require('../updating/githubRelease');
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

module.exports = { License, fetchManifest };
