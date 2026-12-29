/** Barra de proporção (0 a 1). */
export function Meter(props: { value: number; class?: string }) {
    const share = () => Math.round(Math.min(1, Math.max(0, props.value)) * 100);

    return (
        <div
            role="progressbar"
            aria-valuemin="0"
            aria-valuemax="100"
            aria-valuenow={share()}
            class={`h-1.5 overflow-hidden rounded-tag bg-lift ${props.class ?? ''}`}
        >
            <div class="h-full bg-soft transition-[width] duration-300" style={{ width: `${share()}%` }} />
        </div>
    );
}
