const LEVELS = {
    INFO: { color: '\x1b[36m', label: 'INFO' },
    WARN: { color: '\x1b[33m', label: 'WARN', bg: '\x1b[43m' },
    ERROR: { color: '\x1b[31m', label: 'ERROR', bg: '\x1b[41m' },
    DEBUG: { color: '\x1b[34m', label: 'DEBUG' }
};

class Logger {
    constructor(prefix) {
        this.prefix = prefix;
    }

    _formatTimestamp(date) {
        const pad = (n) => String(n).padStart(2, '0');
        return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
    }

    _formatMessage(args) {
        return args.map(arg => {
            // Print only the error message; in an exe the stack is a few lines of tens of thousands of characters of minified code, long and useless (the line number is in fileInfo below)
            if (arg instanceof Error) {
                return arg.message || String(arg);
            } else if (typeof arg === 'object' && arg !== null) {
                try {
                    return JSON.stringify(arg, null, 2);
                } catch {
                    return '[Unserializable Object]';
                }
            } else {
                return String(arg);
            }
        }).join(' ');
    }

    _getFileInfo(stack) {
        const lines = stack.split('\n');
        const targetLine = lines[3] || lines[2];
        const match = targetLine.match(/\((.+?):(\d+):\d+\)$/) || targetLine.match(/at (.+?):(\d+):\d+$/);

        if (match) {
            const [, filePath, lineNumber] = match;
            const fileName = filePath.split(/[/\\]/).pop();
            return `\x1b[2m(${fileName}:${lineNumber})\x1b[0m`;
        }
        return '';
    }

    _print(levelKey, ...args) {
        const timestamp = this._formatTimestamp(new Date());
        const message = this._formatMessage(args);
        const level = LEVELS[levelKey];
        const fileInfo = levelKey !== 'INFO' ? this._getFileInfo(new Error().stack || '') : '';

        const colorTag = `${level.color}[${level.label}]\x1b[0m`;
        const content = level.bg ? `${level.bg}${message}\x1b[0m` : message;

        console.log(`[${timestamp}] [${this.prefix}] ${colorTag} ${content} ${fileInfo}`);
    }

    log(...args) { this._print('INFO', ...args); }
    info(...args) { this._print('INFO', ...args); }
    warn(...args) { this._print('WARN', ...args); }
    error(...args) { this._print('ERROR', ...args); }

    debug(...args) {
        // DEBUG goes to the admin page only, not to the user's console window.
        require('./consoleMirror').debug(`[${this._formatTimestamp(new Date())}] [${this.prefix}] [DEBUG] ${this._formatMessage(args)}`);
    }
}

module.exports = Logger;
