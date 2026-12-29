// Confere as traduções: todo texto usado existe em inglês e espanhol, com os mesmos {campos}, sem sobra.
// Uso: node scripts/i18n.mjs [--soltos]  (--soltos lista textos em português ainda fora do t()/tr!)
import { globSync, readFileSync } from 'node:fs';

const read = (f) => readFileSync(f, 'utf8');
const unquote = (s) => s.replace(/\\(u\{?[0-9a-fA-F]+\}?|x..|[\s\S])/g, (_, c) => (c === 'n' ? '\n' : c === 't' ? '\t' : c[0] === '\n' ? '' : c[0] === 'u' ? String.fromCodePoint(Number.parseInt(c.replace(/[u{}]/g, ''), 16)) : c));
const STR = `'((?:[^'\\\\\\n]|\\\\.)*)'|"((?:[^"\\\\\\n]|\\\\.)*)"`;
const used = { front: new Map(), backend: new Map() };
const add = (where, text, file) => used[where].set(text, file);
const front = globSync('src/**/*.{ts,tsx}').filter((f) => !/dev[\\/]|i18n\.tsx$/.test(f));
for (const f of front) {
    const s = read(f);
    for (const m of s.matchAll(new RegExp(`\\bt\\(\\s*(?:${STR})`, 'g'))) add('front', unquote(m[1] ?? m[2]), f);
    for (const m of s.matchAll(new RegExp(`\\btn\\(\\s*[^'"]*?,\\s*(?:${STR})\\s*,\\s*(?:${STR})`, 'g'))) for (const x of [m[1] ?? m[2], m[3] ?? m[4]]) add('front', unquote(x), f);
    for (const m of s.matchAll(/<Rich\s[^>]*?text=(?:"([^"]*)"|\{'((?:[^'\\]|\\.)*)'\})/g)) add('front', m[1] ?? unquote(m[2]), f);
    // Textos em constantes: marque com /* t */ antes da string.
    for (const m of s.matchAll(new RegExp(`/\\* t \\*/\\s*(?:${STR})`, 'g'))) add('front', unquote(m[1] ?? m[2]), f);
}
const rust = globSync('src-tauri/src/*.rs').filter((f) => !f.endsWith('i18n.rs'));
for (const f of rust) for (const m of read(f).split(/\nmod tests \{/)[0].matchAll(/(?:\btr!\(|\/\* t \*\/)\s*"((?:[^"\\]|\\[\s\S])*)"/g)) add('backend', unquote(m[1].replace(/\\\r?\n\s*/g, '')), f);
// Textos da lista de ports passam por t() na tela.
const list = JSON.parse(read('data/manifest.json'));
const say = (x) => x && add('front', x, 'data/manifest.json');
for (const p of list.ports) {
    say(p.note);
    say(p.sixmNote);
    say(p.prepare?.duration);
    for (const o of p.options ?? []) for (const x of [o.label, o.help, o.hint, ...(o.values ?? []).map((v) => v.label)]) say(x);
    for (const a of p.keys?.actions ?? []) for (const x of [a.label, a.group]) say(x);
}
for (const m of list.mods ?? []) say(m.note);

let bad = 0;
const fail = (text) => { bad++; console.log(text); };
const fields = (s) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join();
for (const lang of ['en', 'es']) {
    const got = { front: {}, backend: {} };
    for (const f of globSync(`src/i18n/${lang}/*.json`)) Object.assign(got[f.endsWith('backend.json') ? 'backend' : 'front'], JSON.parse(read(f)));
    for (const where of ['front', 'backend']) {
        for (const [text, file] of used[where]) {
            const there = got[where][text];
            if (there === undefined) fail(`${lang} falta   ${file}: ${JSON.stringify(text)}`);
            else if (fields(there) !== fields(text)) fail(`${lang} campos  ${file}: ${JSON.stringify(text)}`);
            else if (!there.trim()) fail(`${lang} vazio   ${file}: ${JSON.stringify(text)}`);
        }
        for (const text of Object.keys(got[where])) if (!used[where].has(text)) fail(`${lang} sobra   ${where}: ${JSON.stringify(text)}`);
    }
}
if (process.argv.includes('--soltos')) {
    const pt = /[áéíóúâêôãõçÁÉÍÓÚÂÊÔÃÕÇ]|\b(?:de|do|da|para|com|não|este|esta|port|abrir|fechar|instalar|apagar|usar|voltar|sem)\b/;
    // Tira o que já é traduzido no arquivo inteiro (a chamada pode quebrar em várias linhas), sem mudar a numeração.
    const done = new RegExp(`(?:\\bt\\(\\s*|/\\* t \\*/\\s*)(?:${STR})|\\btn\\(\\s*[^'"]*?,\\s*(?:${STR})\\s*,\\s*(?:${STR})|<Rich\\s[^>]*?text="[^"]*"`, 'g');
    for (const f of front) read(f).replace(done, (m) => m.replace(/[^\n]/g, '')).split('\n').forEach((line, i) => {
        if (/^\s*(\/\/|\*|\/\*\*|import|\{\/\*)/.test(line)) return;
        const rest = line.replace(/class(?:List)?=(?:"[^"]*"|\{`[^`]*`\})/g, '');
        const hits = [...rest.matchAll(new RegExp(`${STR}|\`([^\`]*)\`|>([^<>{}]+)<|^\\s+([A-ZÀ-Ú][^<>{}=;()]{3,})$`, 'g'))].map((m) => m[1] ?? m[2] ?? m[3] ?? m[4] ?? m[5]).filter((x) => x && pt.test(x) && !/^[\w@/.-]+$/.test(x));
        for (const h of hits) fail(`solto  ${f}:${i + 1}: ${h.trim().slice(0, 110)}`);
    });
    for (const f of rust) read(f).split(/\nmod tests \{/)[0].split('\n').forEach((line, i) => {
        if (/^\s*\/\//.test(line)) return;
        for (const m of line.replace(/(?:\btr!\(|\/\* t \*\/)\s*"(?:[^"\\]|\\.)*"/g, '').matchAll(/"((?:[^"\\]|\\.)*)"/g)) if (/[áéíóúâêôãõç]| (?:de|do|da|para|com|este|esta|port|pasta) /i.test(m[1])) fail(`solto  ${f}:${i + 1}: ${m[1].slice(0, 110)}`);
    });
}
console.log(bad ? `${bad} problema(s).` : `Traduções completas: ${used.front.size} textos na tela, ${used.backend.size} no backend.`);
process.exit(bad ? 1 : 0);
