import type { Compat } from '@/launcher/types';

const votes = (c: Compat) => (c.n ? `${c.yes} de ${c.n} testers dizem que funciona` : 'nenhum voto dos testers');

export function compatText(c: Compat, port: string) {
    if (c.verdict === 'broken') return `Relatado quebrado no ${port}: ${votes(c)}.`;
    if (c.verdict === 'works' && c.author) return `O autor diz que funciona no ${port}${c.n ? ` (${votes(c)})` : ''}.`;
    if (c.verdict === 'works') return `Funciona no ${port}: ${votes(c)}.`;
    return `Ninguém confirmou que funciona no ${port} (${votes(c)}).`;
}

export const compatTone = (c: Compat) =>
    c.verdict === 'works' ? 'text-ok' : c.verdict === 'broken' ? 'text-bad' : 'text-soft';
