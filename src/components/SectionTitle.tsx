import { type JSX, Show } from 'solid-js';
import { Glyph } from '@/components/Glyph';

export const SectionTitle = (props: { icon?: string; actions?: JSX.Element; children: JSX.Element }) => (
    <div class="flex min-h-6 shrink-0 flex-wrap items-center justify-between gap-3">
        <h3 class="heading flex items-center gap-2 text-base">
            <Show when={props.icon}>{(svg) => <Glyph svg={svg()} class="size-4 text-soft" />}</Show>
            {props.children}
        </h3>
        {props.actions}
    </div>
);
