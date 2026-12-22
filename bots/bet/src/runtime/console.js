const readline = require('node:readline');

// >stop      stop all bots and exit
// >stop 2    stop bot 2
// 1: hello   make bot 1 say hello
// hello      make every bot say hello

function startConsole(bots, logger, { input = process.stdin, output = process.stdout, exit = process.exit } = {}) {
    const rl = readline.createInterface({ input, output });

    const pick = (index) => {
        const trimmed = String(index ?? '').trim();
        const bot = /^\d+$/.test(trimmed) ? bots[Number.parseInt(trimmed, 10) - 1] : null;
        if (!bot) logger.warn(`無效的 bot 索引: ${index}`);
        return bot;
    };

    rl.on('line', (raw) => {
        const line = raw.trim();
        if (!line) return;

        if (line.startsWith('>')) {
            const [command = '', arg] = line.slice(1).trim().split(/\s+/);
            if (command.toLowerCase() !== 'stop') {
                logger.warn(`未知指令: ${command}`);
                return;
            }
            if (arg) {
                pick(arg)?.stop();
                return;
            }
            logger.warn('正在停止所有 bot...');
            for (const bot of bots) bot.stop();
            rl.close();
            exit(0);
            return;
        }

        const separator = line.indexOf(':');
        if (separator === -1) {
            for (const bot of bots) bot.say(line);
            return;
        }

        const message = line.slice(separator + 1).trim();
        if (!message) {
            logger.warn('請輸入要發送的訊息');
            return;
        }
        pick(line.slice(0, separator))?.say(message);
    });

    return rl;
}

module.exports = { startConsole };
