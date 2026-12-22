// Builds dist/mcf-bet-bot.exe: bun build.js
import { mkdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';

const VERSION = '1.20.1'; // the version src/minecraft/bot.js connects with
const OUT = join(import.meta.dir, 'dist/mcf-bet-bot.exe');

/** Replaces the contents of one file in node_modules, and fails when a new version of it no longer fits the edit */
const rewrite = (filter, edit) => ({
  name: `rewrite ${filter}`,
  setup: ({ onLoad }) => onLoad({ filter }, async ({ path }) => {
    const before = await Bun.file(path).text(), contents = edit(before);
    if (contents === before) throw new Error(`nothing to rewrite in ${path}`);
    return { contents, loader: 'js' };
  }),
});

// minecraft-data loads the files of every version, 300 MB in all: drop the entries of the others
const oneVersion = rewrite(/minecraft-data[\\/]data\.js$/, text =>
  text.replace(/^ {4}'([^']+)': \{\r?\n[\s\S]*?^ {4}\},?\r?\n/gm, (entry, version) => version === VERSION ? entry : ''));

// mineflayer assigns to a getter here: ignored in a plain script, but an error in the strict mode of a bundle
const heldItem = rewrite(/mineflayer[\\/]lib[\\/]plugins[\\/]entities\.js$/, text => text.replace(/^\s*entity\.heldItem = .*$/m, ''));

mkdirSync(join(OUT, '..'), { recursive: true });
rmSync(OUT, { force: true });
await Bun.build({
  entrypoints: [join(import.meta.dir, 'index.js')],
  compile: { outfile: OUT, target: 'bun-windows-x64' },
  minify: { whitespace: true, syntax: true }, // not identifiers: mineflayer looks at class names
  plugins: [oneVersion, heldItem],
});
console.log(`${OUT}  ${(Bun.file(OUT).size / 2 ** 20).toFixed(1)} MB`);
