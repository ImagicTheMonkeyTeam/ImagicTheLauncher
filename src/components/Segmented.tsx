import { For } from 'solid-js';

/** Escolha de uma entre poucas opções: faixa única, a atual preenchida. */
export function Segmented<T extends string>(props: {
    items: { value: T; label: string }[];
    active: T;
    disabled?: boolean;
    onSelect: (value: T) => void;
}) {
    return (
        <div role="tablist" class="inline-flex w-fit gap-0.5 rounded-field border border-line bg-ground p-[3px]">
            <For each={props.items}>
                {(option) => {
                    const current = () => option.value === props.active;
                    return (
                        <button
                            type="button"
                            role="tab"
                            aria-selected={current()}
                            disabled={props.disabled}
                            class={`h-8 cursor-pointer rounded-tag px-3.5 text-sm font-medium transition-colors disabled:cursor-default disabled:opacity-45 ${current() ? 'bg-flame/15 text-flame' : 'text-soft enabled:hover:bg-lift enabled:hover:text-ink'}`}
                            onClick={() => props.onSelect(option.value)}
                        >
                            {option.label}
                        </button>
                    );
                }}
            </For>
        </div>
    );
}
