import type { JSX } from 'solid-js';
import { Glyph } from '@/components/Glyph';
import info from '@/icons/info.svg?raw';

/** Explicação curta que pertence ao bloco de cima. */
export const Note = (props: { children: JSX.Element }) => (
    <aside class="-mt-2 grid grid-cols-[1rem_1fr] items-center gap-x-2 text-sm text-soft">
        <Glyph svg={info} class="size-4" />
        <p>{props.children}</p>
    </aside>
);
