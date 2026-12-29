import { locale, t } from '@/lib/i18n';
export const duration = (seconds: number) => {
    const total = Math.max(0, Math.floor(seconds / 60));
    const days = Math.floor(total / 1440);
    const hours = Math.floor(total / 60) % 24;
    const minutes = total % 60;
    if (days) return `${days} d ${hours} h`;
    return hours ? `${hours} h ${String(minutes).padStart(2, '0')} min` : `${minutes} min`;
};

const AGES = [
    [1440, /* t */ 'há {n} d'],
    [60, /* t */ 'há {n} h'],
    [1, /* t */ 'há {n} min']
] as const;

export const ago = (then: number, now: number) => {
    const minutes = Math.floor((now - then) / 60);
    const step = AGES.find(([size]) => minutes >= size);
    return step ? t(step[1], { n: Math.floor(minutes / step[0]) }) : t('agora');
};

export const decimal = (value: number | null | undefined, places = 1) =>
    value == null
        ? '—'
        : value.toLocaleString(locale(), { minimumFractionDigits: places, maximumFractionDigits: places });

export const percent = (value: number | null | undefined) => (value == null ? '—' : `${Math.round(value * 100)}%`);

export const megabytes = (bytes: number) =>
    `${(bytes / 1048576).toLocaleString(locale(), { maximumFractionDigits: 1 })} MB`;

export const size = (bytes: number) => (bytes < 1073741824 ? megabytes(bytes) : `${decimal(bytes / 1073741824)} GB`);

export const day = (iso: string | null | undefined) => {
    if (!iso) return '—';
    const date = new Date(/^\d{4}-\d{2}-\d{2}$/.test(iso) ? `${iso}T12:00:00` : iso);
    return Number.isNaN(date.getTime()) ? iso : date.toLocaleDateString(locale());
};
