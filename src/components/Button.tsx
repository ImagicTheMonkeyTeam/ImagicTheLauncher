import type { JSX } from 'solid-js';

const KINDS = {
    solid: 'border-transparent dusk bg-origin-border text-flame-ink enabled:hover:brightness-110',
    outline: 'border-edge text-ink enabled:hover:bg-lift enabled:hover:text-strong',
    danger: 'border-bad/50 text-bad enabled:hover:bg-bad/12'
};

export function Button(props: {
    kind?: keyof typeof KINDS;
    /** Só ícone: largura igual à altura. */
    square?: boolean;
    disabled?: boolean;
    title?: string;
    class?: string;
    onClick?: () => void;
    children: JSX.Element;
}) {
    return (
        <button
            type="button"
            class={`inline-flex h-10 cursor-pointer items-center justify-center gap-2 rounded-field border text-sm font-semibold whitespace-nowrap transition-colors disabled:cursor-default disabled:opacity-45 ${props.square ? 'w-10' : 'px-4'} ${KINDS[props.kind ?? 'solid']} ${props.class ?? ''}`}
            title={props.title}
            disabled={props.disabled}
            onClick={() => props.onClick?.()}
        >
            {props.children}
        </button>
    );
}
