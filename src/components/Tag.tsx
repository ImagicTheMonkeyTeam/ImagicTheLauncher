import type { JSX } from 'solid-js';

const TONES = {
    plain: 'border-edge text-soft',
    accent: 'border-flame/45 text-flame',
    ok: 'border-ok/40 text-ok',
    bad: 'border-bad/45 text-bad'
};

export const Tag = (props: { tone?: keyof typeof TONES; title?: string; children: JSX.Element }) => (
    <span
        title={props.title}
        class={`inline-block shrink-0 rounded-tag border px-1.5 text-caption leading-5 font-medium whitespace-nowrap ${TONES[props.tone ?? 'accent']}`}
    >
        {props.children}
    </span>
);
