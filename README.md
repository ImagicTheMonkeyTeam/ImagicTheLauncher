# ImagicTheLauncher

Launcher para Windows que junta num lugar só os ports e mods da comunidade: ranking, notas, novidades e a instalação direto das releases oficiais de cada autor.

[English](#english) · Interface em português, inglês e espanhol.

![Ranking do launcher, com a interface em inglês](portwatch/1-ranking.png)

## Baixar

[Instalador da última versão](../../releases/latest) (Windows 10 e 11). Quem prefere não instalar pode baixar o zip **portátil** na mesma página. O launcher instalado se atualiza sozinho. O instalador não tem assinatura paga da Microsoft, então o Windows pode mostrar um aviso na primeira vez.

## O que ele faz

- **Ranking:** nota, FPS, quedas por hora e memória de cada port, pelos relatos da comunidade, com filtro e recomendação para o seu PC.
- **Instalar e atualizar:** um clique, direto da fonte oficial de cada autor, conferindo tamanho e hash quando a fonte os publica. Dá para escolher a versão, fixar e voltar à anterior.
- **Saves:** backup antes de jogar e de atualizar, restaurar, importar, exportar, dar nome e trazer os saves de outro port.
- **Mods:** catálogo com o que os testers dizem, instalar de um arquivo, ligar e desligar, perfis e jogar sem mods.
- **Ajustes por port:** opções de lançamento, teclas e preparo de shaders, só onde o autor documenta.
- **Quando algo dá errado:** explica o erro e mostra o que mudou desde a última vez que funcionou, com botão para desfazer.
- **Servidores** de várias plataformas numa lista só, com busca e filtros.
- **Seu PC:** checagem de Windows, driver, memória e discos, sem mudar nada, e quanto cada port ocupa.
- Atalho por port, uso com controle, novidades e status opcional no Discord.

## O que ele não faz

- **Não hospeda nada.** Nenhum port, mod ou runtime é espelhado, reempacotado ou redistribuído por este projeto. Cada download sai do seu PC direto para a fonte oficial.
- **Não tem arquivos do jogo.** Você precisa da sua própria cópia.

## Compilar e testar

Requisitos: Windows, [Node.js](https://nodejs.org/) LTS, [Rust](https://rustup.rs/) estável com o toolchain MSVC (Visual Studio Build Tools) e o WebView2 (já vem no Windows 11).

```powershell
npm ci
npm run tauri dev      # roda em modo de desenvolvimento
npm run tauri build    # gera o instalador em src-tauri\target\release\bundle
cargo test --manifest-path src-tauri\Cargo.toml
node scripts/i18n.mjs  # confere as traduções
```

Um build seu continua lendo a lista de ports e procurando atualizações no repositório oficial de releases (`src-tauri/src/config.rs`). Se for distribuir uma versão modificada, troque esse endereço e a chave pública dos dados.

## Relatar um problema

Abra uma [issue](../../issues) com a versão do launcher, o port e o que aconteceu. O botão **Empacotar logs** gera um .zip sem seu nome de usuário, nome do PC ou senhas; confira o conteúdo antes de anexar. Problema dentro de um port é com o autor do port.

Autor de um port ou detentor de direitos que queira um item fora da lista: abra uma issue ou escreva para imagicthemonkey@proton.me.

## Licença e créditos

Código sob a [GNU GPL versão 3](LICENSE).

Projeto independente, sem vínculo com os autores dos ports, com os sites consultados ou com os donos do jogo. Cada port e mod pertence ao seu autor e segue a licença dele. Use por sua conta e risco.

- Dados da comunidade (notas, FPS, mods): [PortWatch](https://portwatch-vi.xyz/).
- Fonte [Archivo](https://github.com/Omnibus-Type/Archivo), sob a SIL Open Font License 1.1.
- Ícones de [Lucide](https://lucide.dev/), [Hugeicons](https://hugeicons.com/) e [Simple Icons](https://simpleicons.org/): licenças em [src/icons/LICENSES.txt](src/icons/LICENSES.txt).
- Feito com [Tauri](https://tauri.app/), [SolidJS](https://www.solidjs.com/) e [Tailwind CSS](https://tailwindcss.com/).

---

## English

A free and open source Windows launcher that brings the community's PC ports and mods together in one place: ranking, scores, news, and installs straight from each author's official release. The interface is in English, Portuguese and Spanish.

**Download:** [latest installer](../../releases/latest) (Windows 10 and 11), or the **portable** zip on the same page. The installed version updates itself. The installer has no paid Microsoft signature, so Windows may show a warning the first time.

**What it does**

- **Ranking:** score, FPS, crashes per hour and memory use of each port, from community reports, with a filter and a recommendation for your PC.
- **Install and update:** one click, from each author's official source, with size and hash checks when the source publishes them. Pick a version, pin it, or go back to the previous one.
- **Saves:** backups before playing and before updating, with restore, import, export, names, and a way to bring saves from another port.
- **Mods:** a catalogue with what testers say, install from a file, on/off switches, profiles, and play without mods.
- **Per-port tuning:** launch options, keys and shader preparation, only where the author documents them.
- **When something breaks:** it explains the error and shows what changed since the port last worked, with a button to undo it.
- **Servers** from several platforms in one list, with search and filters.
- **Your PC:** checks Windows, driver, memory and drives without changing anything, and shows how much each port takes.

**What it does not do:** it hosts nothing. No port, mod or runtime is mirrored, repacked or redistributed, and it has no game files: you need your own copy.

**Removal requests:** port authors and rights holders can open an issue or write to imagicthemonkey@proton.me.

Licensed under the [GNU GPL version 3](LICENSE). Independent project, not affiliated with the port authors, the sites it reads or the owners of the game. Each port and mod belongs to its author and follows its own licence.
