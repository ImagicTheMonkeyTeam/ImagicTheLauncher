import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { openUrl } from '@tauri-apps/plugin-opener';
import type { Resource } from 'solid-js';
import { t } from '@/lib/i18n';

export const inTauri = '__TAURI_INTERNALS__' in window;

export async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    if (!inTauri && import.meta.env.DEV) {
        const { mock } = await import('@/dev/mocks');
        return mock(command, args) as Promise<T>;
    }
    return invoke<T>(command, args);
}

export function onEvent<T>(name: string, handler: (payload: T) => void) {
    if (!inTauri) {
        if (import.meta.env.DEV) window.addEventListener(`mock:${name}`, (e) => handler((e as CustomEvent<T>).detail));
        return;
    }
    listen<T>(name, (event) => handler(event.payload));
}

export function open(url: string) {
    if (!url.startsWith('https://')) return;
    if (inTauri) openUrl(url);
    else window.open(url, '_blank', 'noopener');
}

export async function pickFolder(): Promise<string | null> {
    if (!inTauri) return null;
    const { open: dialog } = await import('@tauri-apps/plugin-dialog');
    const picked = await dialog({ directory: true, title: t('Pasta do jogo') });
    return typeof picked === 'string' ? picked : null;
}

export const settled = <T>(resource: Resource<T>): T | undefined =>
    resource.state === 'ready' || resource.state === 'refreshing' ? resource.latest : undefined;

export const reason = (error: unknown) => (error instanceof Error ? error.message : String(error));
