import type { JSX } from 'solid-js';

/** Cabeçalho da barra lateral e das páginas: mesma altura, então os fios de baixo formam uma linha só. */
export const Masthead = (props: { class?: string; children: JSX.Element }) => (
    <header data-tauri-drag-region class={`masthead ${props.class ?? ''}`}>
        {props.children}
    </header>
);
