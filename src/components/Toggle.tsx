export const Toggle = (props: {
    checked: boolean;
    label: string;
    id?: string;
    disabled?: boolean;
    onChange: (checked: boolean) => void;
}) => (
    <button
        type="button"
        role="switch"
        id={props.id}
        aria-label={props.label}
        aria-checked={props.checked}
        disabled={props.disabled}
        class={`flex h-6 w-11 shrink-0 cursor-pointer items-center rounded-field border p-0.5 transition-colors disabled:cursor-default disabled:opacity-45 ${props.checked ? 'justify-end border-flame bg-flame/25' : 'justify-start border-edge bg-ground'}`}
        onClick={() => props.onChange(!props.checked)}
    >
        <span class={`size-4.5 rounded-tag ${props.checked ? 'dusk' : 'bg-soft'}`} />
    </button>
);
