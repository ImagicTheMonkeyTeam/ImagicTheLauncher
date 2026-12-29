import { LAB_SITE } from '@/launcher/store';
import { open } from '@/lib/api';

export function LabCredit(props: { href?: string }) {
    return (
        <button type="button" class="link text-xs" onClick={() => open(props.href ?? LAB_SITE)}>
            Dados: PortWatch
        </button>
    );
}
