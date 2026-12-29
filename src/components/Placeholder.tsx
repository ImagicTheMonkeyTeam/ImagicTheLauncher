import { Show } from 'solid-js';
import { Glyph } from '@/components/Glyph';

/** Estado vazio, de erro ou de carregamento de uma área inteira. */
export const Placeholder = (props: { icon: string; title: string; text?: string; class?: string }) => (
    <div class={`grid content-center justify-items-center gap-2 p-8 text-center text-sm ${props.class ?? ''}`}>
        <Glyph svg={props.icon} class="mb-2 size-9 text-soft" />
        <strong class="heading text-base">{props.title}</strong>
        <Show when={props.text}>
            <span class="max-w-80 text-soft">{props.text}</span>
        </Show>
    </div>
);
