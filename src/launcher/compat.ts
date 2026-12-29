import type { Compat } from '@/launcher/types';
import { t } from '@/lib/i18n';

const votes = (c: Compat) =>
    c.n ? t('{yes} de {n} testers dizem que funciona', { yes: c.yes, n: c.n }) : t('nenhum voto dos testers');

export function compatText(c: Compat, port: string) {
    if (c.verdict === 'broken') return t('Relatado quebrado no {port}: {votes}.', { port, votes: votes(c) });
    if (c.verdict === 'works' && c.author)
        return c.n
            ? t('O autor diz que funciona no {port} ({votes}).', { port, votes: votes(c) })
            : t('O autor diz que funciona no {port}.', { port });
    if (c.verdict === 'works') return t('Funciona no {port}: {votes}.', { port, votes: votes(c) });
    return t('Ninguém confirmou que funciona no {port} ({votes}).', { port, votes: votes(c) });
}

export const compatTone = (c: Compat) =>
    c.verdict === 'works' ? 'text-ok' : c.verdict === 'broken' ? 'text-bad' : 'text-soft';
