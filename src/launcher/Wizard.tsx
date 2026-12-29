import { createResource, createSignal, For, Match, Show, Switch } from 'solid-js';
import { Button } from '@/components/Button';
import { FactList } from '@/components/FactList';
import { Glyph } from '@/components/Glyph';
import { Note } from '@/components/Note';
import check from '@/icons/checkmark-circle-02.svg?raw';
import { LabCredit } from '@/launcher/LabCredit';
import { PcCheck } from '@/launcher/pages/PcCheck';
import { GameFolder } from '@/launcher/pages/Settings';
import { boot, LAB_SITE, labOn, setPage, setWizardOpen } from '@/launcher/store';
import type { Pick } from '@/launcher/types';
import { call, reason, settled } from '@/lib/api';
import { decimal } from '@/lib/format';
import { useModal } from '@/lib/hooks';

const STEPS = ['Pasta do jogo', 'Seu PC', 'Recomendado para este PC'];

/** First-run assistant: game folder, the PC, and one port recommended with its reasons. */
export function Wizard() {
    const [step, setStep] = createSignal(0);
    const [pick] = createResource(
        () => step() === 2,
        () => call<Pick | null>('recommend')
    );
    const close = (then?: () => void) => {
        call('wizard_done', { done: true }).catch(() => null);
        setWizardOpen(false);
        then?.();
    };
    let box: HTMLDivElement | undefined;
    useModal(
        () => box,
        () => close()
    );
    const sys = () => boot()?.system;

    return (
        <div class="fixed inset-0 z-50 grid place-items-center bg-ground/85">
            <div
                ref={box}
                role="dialog"
                aria-modal="true"
                aria-label="Assistente de primeira vez"
                class="relative flex max-h-[90vh] w-[44rem] animate-rise flex-col gap-5 rounded-card border border-edge bg-panel p-6 shadow-2xl"
            >
                <header class="flex flex-col gap-1">
                    <span class="text-sm text-soft">
                        Primeiros passos · {step() + 1} de {STEPS.length}
                    </span>
                    <h2 class="heading text-2xl">{STEPS[step()]}</h2>
                    <div class="mt-2 flex gap-1.5">
                        <For each={STEPS}>
                            {(_, i) => <span class={`h-0.5 flex-1 ${i() <= step() ? 'dusk' : 'bg-line'}`} />}
                        </For>
                    </div>
                </header>
                <div class="-mx-2 flex min-h-0 flex-col gap-4 overflow-y-auto px-2 text-sm">
                    <Switch>
                        <Match when={step() === 0}>
                            <p class="text-soft">
                                O launcher procura o jogo pelo MicrosoftGame.config em todos os discos. Se achar mais de
                                uma cópia, escolha qual usar.
                            </p>
                            <GameFolder />
                        </Match>
                        <Match when={step() === 1}>
                            <FactList
                                items={[
                                    { label: 'Placa', value: sys()?.gpu ?? 'Não detectada' },
                                    { label: 'Memória de vídeo', value: `${decimal(sys()?.vramGb)} GB` },
                                    { label: 'Memória RAM', value: `${decimal(sys()?.ramGb)} GB` },
                                    { label: 'Processador', value: sys()?.cpu ?? '—' }
                                ]}
                            />
                            <PcCheck />
                        </Match>
                        <Match when={step() === 2}>
                            <Switch>
                                <Match when={pick.state === 'errored'}>
                                    <Note>Não deu para recomendar agora. {reason(pick.error)}</Note>
                                </Match>
                                <Match when={pick.loading}>
                                    <Note>Comparando os ports com o seu PC…</Note>
                                </Match>
                                <Match when={settled(pick) === null}>
                                    <Note>
                                        Pelos dados do PortWatch, nenhum port da lista cabe com folga no seu PC. Veja o
                                        ranking para decidir.
                                    </Note>
                                </Match>
                                <Match when={settled(pick)}>
                                    {(p) => (
                                        <div class="flex flex-col gap-3 rounded-card p-5 panel">
                                            <b class="text-xl heading ">{p().name}</b>
                                            <ul class="flex flex-col gap-2">
                                                <For each={p().reasons}>
                                                    {(r) => (
                                                        <li class="flex gap-2">
                                                            <Glyph svg={check} class="mt-0.5 size-4 shrink-0 text-ok" />
                                                            {r}
                                                        </li>
                                                    )}
                                                </For>
                                            </ul>
                                            <Show when={labOn()}>
                                                <LabCredit href={LAB_SITE} />
                                            </Show>
                                        </div>
                                    )}
                                </Match>
                            </Switch>
                        </Match>
                    </Switch>
                </div>
                <footer class="flex items-center gap-3">
                    <Button kind="outline" onClick={() => close()}>
                        Pular
                    </Button>
                    <span class="flex-1 text-xs text-soft">Dá para abrir de novo em Configurações.</span>
                    <Show when={step() > 0}>
                        <Button kind="outline" onClick={() => setStep(step() - 1)}>
                            Voltar
                        </Button>
                    </Show>
                    <Show
                        when={step() < STEPS.length - 1}
                        fallback={
                            <Show
                                when={settled(pick)}
                                fallback={
                                    <Button
                                        disabled={pick.loading}
                                        onClick={() => close(() => setPage({ name: 'ranking' }))}
                                    >
                                        {pick.loading ? 'Comparando…' : 'Ver ranking'}
                                    </Button>
                                }
                            >
                                {(p) => (
                                    <Button
                                        onClick={() => {
                                            // Read before closing: closing ends the <Show> that holds p().
                                            const id = p().id;
                                            close(() => setPage({ name: 'port', id }));
                                        }}
                                    >
                                        Abrir {p().name}
                                    </Button>
                                )}
                            </Show>
                        }
                    >
                        <Button onClick={() => setStep(step() + 1)}>Próximo</Button>
                    </Show>
                </footer>
            </div>
        </div>
    );
}
