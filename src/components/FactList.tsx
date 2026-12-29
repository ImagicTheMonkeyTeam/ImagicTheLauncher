import { For, type JSX } from 'solid-js';

/** Pares nome/valor num bloco só, separados por fios. */
export const FactList = (props: { items: { label: string; value: JSX.Element }[] }) => (
    <dl class="panel grid shrink-0 grid-cols-[auto_minmax(0,1fr)] rounded-card px-4 text-sm">
        <For each={props.items}>
            {(fact) => (
                <div class="col-span-2 grid h-10 grid-cols-subgrid items-center gap-x-6 border-line not-first:border-t">
                    <dt class="text-soft">{fact.label}</dt>
                    <dd class="truncate text-right font-semibold text-strong tabular-nums">{fact.value}</dd>
                </div>
            )}
        </For>
    </dl>
);
