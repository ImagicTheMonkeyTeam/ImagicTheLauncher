import { createSignal, For, type JSX } from 'solid-js';

export type Lang = 'pt' | 'en' | 'es';
type Vars = Record<string, string | number>;

const files = import.meta.glob<Record<string, string>>('/src/i18n/*/*.json', { eager: true, import: 'default' });
const table = (lang: string) =>
    Object.assign({}, ...Object.entries(files).flatMap(([path, words]) => (path.includes(`/${lang}/`) ? [words] : [])));
const words: Record<'en' | 'es', Record<string, string>> = { en: table('en'), es: table('es') };

const guess = (tag: string): Lang => (tag.startsWith('pt') ? 'pt' : tag.startsWith('es') ? 'es' : 'en');

const [lang, set] = createSignal<Lang>(guess(navigator.language.toLowerCase()));

export { lang };
export const setLang = (next: Lang) => {
    set(next);
    document.documentElement.lang = locale();
};
export const locale = () => ({ pt: 'pt-BR', en: 'en-US', es: 'es-ES' })[lang()];

// O texto em português é a chave: sem tradução, aparece ele mesmo.
const found = (text: string) => {
    const now = lang();
    return now === 'pt' ? text : (words[now][text] ?? text);
};

/** `t('Atualizando {name}…', { name })` */
export const t = (text: string, vars?: Vars) =>
    vars ? found(text).replace(/\{(\w+)\}/g, (all, key) => (key in vars ? String(vars[key]) : all)) : found(text);

/** Singular e plural; `{n}` sai no formato do idioma. */
export const tn = (n: number, one: string, other: string, vars?: Vars) =>
    t(n === 1 ? one : other, { n: n.toLocaleString(locale()), ...vars });

/** Frase inteira com elementos no meio: `<Rich text="Baixe em {link}." parts={{ link: () => <a … /> }} />` */
export const Rich = (props: { text: string; parts: Record<string, () => JSX.Element> }) => (
    <For each={found(props.text).split(/(\{\w+\})/)}>
        {(piece) => props.parts[piece.slice(1, -1)]?.() ?? <>{piece}</>}
    </For>
);
