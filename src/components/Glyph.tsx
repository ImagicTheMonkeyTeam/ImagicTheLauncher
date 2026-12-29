/** Ícone SVG importado como texto: ocupa a caixa dada e herda a cor do texto. */
export const Glyph = (props: { svg: string; class?: string }) => (
    <i aria-hidden="true" class={`inline-grid shrink-0 *:size-full ${props.class ?? ''}`} innerHTML={props.svg} />
);
