# ImagicTheLauncher

Launcher para Windows que junta num lugar só os ports e mods da comunidade: ranking, notas, novidades e a instalação direto das releases oficiais de cada autor.

## Baixar

[Instalador da última versão](../../releases/latest) (Windows 10 e 11). O launcher se atualiza sozinho. O instalador não tem assinatura paga da Microsoft, então o Windows pode mostrar um aviso na primeira vez.

## O que ele faz

- Mostra cada port com a nota, o FPS e o status que a comunidade reporta.
- Instala e atualiza os ports a partir da fonte oficial de cada autor, conferindo tamanho e hash quando a fonte os publica.
- Instala alguns mods e runtimes, também direto de quem os publica.
- Faz backup dos saves e avisa quando um port saiu do ar na fonte.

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
```

Um build seu continua lendo a lista de ports e procurando atualizações no repositório oficial de releases (`src-tauri/src/config.rs`). Se for distribuir uma versão modificada, troque esse endereço e a chave pública dos dados.

## Relatar um problema

Abra uma [issue](../../issues) com a versão do launcher, o port e o que aconteceu. O botão **Empacotar logs** gera um .zip sem seu nome de usuário, nome do PC ou senhas; confira o conteúdo antes de anexar. Problema dentro de um port é com o autor do port.

Autor de um port ou detentor de direitos que queira um item fora da lista: abra uma issue.

## Licença e créditos

Código sob a [GNU GPL versão 3](LICENSE).

Projeto independente, sem vínculo com os autores dos ports, com os sites consultados ou com os donos do jogo. Cada port e mod pertence ao seu autor e segue a licença dele. Use por sua conta e risco.

- Dados da comunidade (notas, FPS, mods): [PortWatch](https://portwatch-vi.xyz/).
- Fonte [Archivo](https://github.com/Omnibus-Type/Archivo), sob a SIL Open Font License 1.1.
- Ícones de [Lucide](https://lucide.dev/), [Hugeicons](https://hugeicons.com/) e [Simple Icons](https://simpleicons.org/): licenças em [src/icons/LICENSES.txt](src/icons/LICENSES.txt).
- Feito com [Tauri](https://tauri.app/), [SolidJS](https://www.solidjs.com/) e [Tailwind CSS](https://tailwindcss.com/).
