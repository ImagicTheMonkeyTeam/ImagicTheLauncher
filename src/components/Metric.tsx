import { type JSX, Show } from 'solid-js';

/** Um número em destaque; o pai é um <dl>. */
export const Metric = (props: { label: string; value: JSX.Element; suffix?: string }) => (
    <div class="panel rounded-field px-3.5 py-3">
        <dt class="text-sm text-soft">{props.label}</dt>
        <dd class="heading mt-1 text-2xl tabular-nums">
            {props.value}
            <Show when={props.suffix}>
                <small class="text-sm font-medium text-soft">{props.suffix}</small>
            </Show>
        </dd>
    </div>
);
