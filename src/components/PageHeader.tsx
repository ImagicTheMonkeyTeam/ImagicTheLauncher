import { type JSX, Show } from 'solid-js';
import { Glyph } from '@/components/Glyph';
import { Masthead } from '@/components/Masthead';

export const PageHeader = (props: { icon: string; title: string; subtitle?: string; actions?: JSX.Element }) => (
    <Masthead class="-mx-gutter px-gutter [--line-from:-15rem]">
        <Glyph svg={props.icon} class="size-7 text-soft" />
        <div class="min-w-0 flex-1">
            <h1 class="heading truncate text-3xl leading-tight">{props.title}</h1>
            <Show when={props.subtitle}>
                <p class="truncate text-sm text-soft">{props.subtitle}</p>
            </Show>
        </div>
        <Show when={props.actions}>
            <div class="flex shrink-0 items-center gap-3">{props.actions}</div>
        </Show>
    </Masthead>
);
