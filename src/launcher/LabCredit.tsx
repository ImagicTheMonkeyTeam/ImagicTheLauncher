import { LAB_SITE } from '@/launcher/store';
import { open } from '@/lib/api';
import { t } from '@/lib/i18n';

export function LabCredit(props: { href?: string }) {
    return (
        <button type="button" class="link text-xs" onClick={() => open(props.href ?? LAB_SITE)}>
            {t('Dados: PortWatch')}
        </button>
    );
}
