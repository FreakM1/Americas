# Rodada 7: o menu F1 do VIctory-NVIDIA de volta, no jogo

Fonte (so leitura, nunca executada): `..\VIctory-NVIDIA-trustno1` (HEAD `9ce3cf9`, 28/11/2026). Lidos: `host/menu.rs` (1528 linhas), `host/font.rs`,
`bindings.ini`, `victory-hle/.../mnk.rs` e os commits `2a66ef1` (F1: MOUSE AND KEYBOARD on or off), `4715a42` (controles de mouse e teclado) e
`f4608f0` (F1 solta o mouse e define os bindings). Plano de origem: `docs-menu-nvidia.md` (tabela dos 32 itens). Rodada anterior: `docs-rodada6.md`.
Esta rodada revoga a remocao do menu F1 pedida antes. Backups: `%LOCALAPPDATA%\Temp\r7orig\` (`*.orig` e `freak-play.exe.bak`).
NADA foi testado no jogo (o jogo nao foi aberto).

## 1. O que foi portado
Licenca: o `LICENSE` do clone e a GPL v3 e o `Cargo.toml` dele diz `license = "GPL-3.0-or-later"`, igual ao nosso: portar e permitido. Atribuicao mantida nos
cabecalhos de `host/menu.rs`, `host/font.rs`, `menu_settings.rs`, no rodape do proprio menu (`MENU FROM GITHUB.COM/TRUSTNO1-CODER/VICTORY-NVIDIA`) e em
`README-FREAKSHOW.md`.

| Arquivo (nosso) | O que e |
|---|---|
| `crates/victory-gpu/src/host/menu.rs` (novo) | Menu F1: caixa 60x29 de texto, thread de teclas, modelo linha/valor, desenho na copia do swap chain, lista KEY BINDINGS. Estrutura e textos do autor; linhas, arquivo e efeitos sao nossos (varias variaveis por linha, linhas cinza, `Choice`). |
| `crates/victory-gpu/src/host/font.rs` (novo) | Fonte 5x7 pixelada do autor (+ `%` e `\|`) e `colours()` com uma 3a cor (cinza) para as linhas nao implementadas. O `panel.rs` mantem a tabela dele. |
| `crates/victory-gpu/src/menu_settings.rs` (novo, `pub`) | Arquivo `menu-settings.txt`: caminho, leitura/escrita atomica, `KEYS` (lista branca), `apply()` por cima do ambiente, `archive()`, `original()`. So `std`: o mesmo formato e contado pelo launcher. |
| `crates/victory-gpu/src/lib.rs` | `SETTINGS_MENU_OPEN`, `mnk_on()/set_mnk()`, `INPUT_BINDINGS_CHANGED`, `pub mod menu_settings`. |
| `crates/victory-gpu/src/host.rs` | `mod font; mod menu;`, campo `menu` no presenter, `menu.draw` logo depois de `panel.draw` e `menu.frame()` logo depois de `panel.frame()` (so builds com `diagnostics`, como o painel; o build play tem). |
| `crates/victory-gpu/src/host/panel.rs` | FPS AT THE TOP e STATS PANEL ao vivo: `set_line/set_panel/panel_on/line_on` e um pedido pendente (`WANT`) que o proximo quadro aplica como se fosse o F3. F3 continua igual. |
| `crates/victory-hle/src/modules/gameinput.rs` | Com o menu aberto (ou `MOUSE AND KEYBOARD` desligado) o titulo nao ve teclado/mouse do PC e o cursor e solto; `bindings()` e relido quando o KEY BINDINGS muda o `input.ini`; `key_vks` aceita `0xNN`. |
| `crates/victory-hle/src/modules/lifecycle.rs` | `menu_moved()`: o `ClipCursor` do MOUSE CAPTURE e solto enquanto o menu esta aberto e recolocado ao fechar. |
| `crates/victory-hle/src/lib.rs` | reexporta `menu_settings` (sem dependencia nova no `apps/victory`, `Cargo.lock` intacto). |
| `apps/victory/src/main.rs` | Reativa a leitura: `run`, `warm` e `shaders` aplicam `menu-settings.txt` por cima do ambiente (no lugar do aviso "found and ignored"). `VICTORY_MENU_CONSOLE` vence `--console`. |
| `launcher/Freak-Launcher.ps1`, `launcher/CONTRACT.md`, `README-FREAKSHOW.md`, `tools/Build-Native.cmd` (so o comentario) | Ver secoes 4 e 5. |

### Mouse e teclado dos commits novos (compatibilidade com o nosso `gameinput.rs`)
- **NAO portei o `mnk.rs`** (288 linhas): ele cria um segundo mapeamento teclado/mouse -> controle com `bindings.ini` proprio (`Sensitivity`, `MoveUp`...), que
  duplicaria o que o nosso `gameinput.rs` ja faz (pad substituto: WASD, mouse como direito, `input.ini`, F4, Alt). Os dois juntos dariam entrada dobrada.
- **MOUSE AND KEYBOARD (on/off)**: portado sobre o nosso pad substituto. `VICTORY_MNK=0` (ou a linha em OFF) = o PC nao aciona o pad substituto (so controle real
  e `VICTORY_KEYS`). Padrao LIGADO (como era). **Ao vivo** (atomico `victory_gpu::mnk_on()`). F4 continua alternando so o "mouse como analogico".
- **F1 solta o mouse**: com o menu aberto o titulo nao ve teclado nem mouse (as teclas do menu nao chegam ao jogo), o cursor volta a ser a seta e o clip do
  MOUSE CAPTURE e liberado; fechando, volta. O jogo so recebe o teclado de volta quando a tecla que fechou (Esc/Enter/F1) e solta, para Esc nao abrir o menu pause.
- **KEY BINDINGS**: portado, mas editando o NOSSO `input.ini` (mesmo formato `Nome = Tecla, Tecla`): nomes `LeftUp/LeftDown/LeftLeft/LeftRight`, `RT`, `LT`, `A`, `B`, `X`, `Y`,
  `LB`, `RB`, `L3`, `R3`, `Menu`, `View`, `Dpad*` e `MouseSensitivity` (passo 0,1; 0,1..5,0). Enter na linha, depois a tecla/botao; Esc cancela; valido na hora.
  Teclas sem nome no `input.ini` sao recusadas com aviso (nao grava `0xNN`).
  Limites: Esc e F1 nao podem ser ligados (Esc cancela); o botao PLAY do launcher reescreve as linhas `Mouse...` do `input.ini` (a sensibilidade do launcher vence na proxima partida).

## 2. Linhas do menu e variaveis (ordem da foto; 22 linhas, 21 visiveis por console)
Legenda: ao vivo = aplica na hora; `*` = vale no proximo inicio. "Cinza" = lista, diz NOT IMPLEMENTED, nunca grava. "(var)" = as variaveis que a linha escreve em `menu-settings.txt`.

| # | Linha | Valores | Variavel(is) | Ao vivo? |
|---|---|---|---|---|
| 1 | DLSS | cinza | nenhuma | - |
| 2 | FRAME GENERATION | cinza | nenhuma | - |
| 3 | FRAME GEN TYPE | cinza | nenhuma | - |
| 4 | MFG UNLOCKER (MOD, RTX 20/30) | cinza (nao portado, nunca baixa nada) | nenhuma | - |
| 5 | FRAME RATE CAP | NONE / 120 / 60 / 30 (THE GAME) | `VICTORY_FRAME_INTERVAL_MS` = 1 / 8.333 / 16.667 / vazio, e `VICTORY_FRAME_INTERVAL_US` = vazio (o `_MS` patcha o limite de 30 do titulo e vence o `_US`; so o `_US` nao levantaria o limite) | `*` |
| 6 | FPS AT THE TOP | ON / OFF | `VICTORY_FPS_LINE` = 1 / vazio | **sim** (`panel::set_line`; aparece com o painel F3 desligado) |
| 7 | STATS PANEL (F3) | ON / OFF | `VICTORY_PANEL` = 1 / vazio | **sim** (`panel::set_panel`) |
| 8 | FULLSCREEN (NO BORDER) | OFF / ON | `VICTORY_FULLSCREEN` | `*` |
| 9 | MOUSE CAPTURE | OFF / ON | `VICTORY_MOUSE_CAPTURE` | `*` |
| 10 | MOUSE AND KEYBOARD | ON / OFF | `VICTORY_MNK` = vazio / 0 | **sim** (`set_mnk`) |
| 11 | ENGLISH KEYBOARD | OFF / ON | `VICTORY_IME_ENGLISH` | `*` |
| 12 | CONSOLE | SERIES X / SERIES S (FASTER) | `VICTORY_MENU_CONSOLE` (substitui `--console`) | `*` |
| 13 | SERIES X PICTURE (so com Series X) | 3840X2160 (THE GAME) / 2560X1440 / 1080P TO 1440P | `VICTORY_NATIVE_1440P` e `VICTORY_RENDER_1080P` (vazio/1, vazio/vazio, vazio/1) | `*` |
| 14 | SERIES S PICTURE (so com Series S) | 0.75 / 0.667 (DEFAULT) / 0.58 / 0.5 (FASTEST) | `VICTORY_RENDER_SCALE` + `VICTORY_OWN_UPSCALER=1` | `*` |
| 15 | DLSS MODEL | cinza | nenhuma | - |
| 16 | LIGHT ESTIMATE | 0.8 / 1 / 0.5 / OFF | `VICTORY_AMBIENT` (OFF = remove, ate a luz plana `constant:` do launcher) | `*` |
| 17 | REFLECTION ESTIMATE | ON / OFF | `VICTORY_AMBIENT_SPECULAR` | `*` |
| 18 | FOG CAP | 1.5 / 1 / 2 / NONE | `VICTORY_AMBIENT_AIR` | `*` |
| 19 | RAY TRACING (SLOW, BROKEN) | OFF / ON | `VICTORY_BVH_BUILDER` | `*` |
| 20 | WATER LIGHT | ON / OFF (NO DARK BLOCKS) | `VICTORY_WATER_SKIP` (inverso: OFF = `1`) | `*` |
| 21 | HEAT HAZE AND DECAL DEFRAG | LEFT OUT / RUN (SLOWER, SMEARS) | `VICTORY_LEAVE_OUT` = `02384a60fda6f2d0,731a39171b568298` / vazio | `*` |
| 22 | EARLY DEPTH TEST | OFF / ON | `VICTORY_EARLY_DEPTH` (retraducao: primeiro inicio longo, rode o aquecimento) | `*` |

Acoes: **KEY BINDINGS (MOUSE AND KEYBOARD)**, **RESET IN-GAME OVERRIDES (N SAVED)** (Enter duas vezes), **CLOSE**. Rodape: `* = CHANGED: APPLIES AT THE NEXT START UNLESS LIVE`
(troca por uma nota de estado: `SAVED. ON NOW`, `SAVED. APPLIES AT THE NEXT START`, `ARCHIVED...`, `NOT IMPLEMENTED...`); 3 linhas de ajuda (variavel e efeito) abaixo da lista.
Linha de titulo e de ajuda como na foto (`SETTINGS ... F1 OR ESC CLOSES`, `UP/DOWN PICK  LEFT/RIGHT CHANGE  ENTER DOES IT`).
- **Nunca escala 1.0 na Series S**: a linha 14 nao oferece 1.0 (teste `series_s_is_never_offered_a_full_size_scene`) e `apply()` ignora `VICTORY_RENDER_SCALE >= 0.99` quando o console e Series S.
  Os rotulos sao a escala, nao pixels (a saida da Series S aqui nao foi medida); 0.5 foi relatado pelo autor como derrubando o titulo sem o upscaler proprio (`0xc0000094`): aqui o upscaler proprio e ligado junto, mas 0.5 e 0.58 nao foram testados.
- Valor que nao e nenhum da linha (ex.: `VICTORY_AMBIENT=constant:0.70` do launcher) aparece como esta (`CONSTANT:0.70`); a 1a tecla Direita/Esquerda vai para o primeiro/ultimo valor.
- NAO entraram as linhas 22-32 da tabela do autor (SKIP BIG COPY-BACKS, SOFT VIEWS, TEXTURE NO WAIT, RELAY, CARD STEPS, INDIRECT BATCH, CARD COMPARES FROM, CONSTANTS HEAP IN PLACE, THIN LISTS, JOIN PARTS,
  ASYNC SUBMIT) nem SAVE AND RESTART / PRELOAD / EXPORT / IMPORT SAVE: nao estavam na lista pedida (a foto mostra as 20 primeiras) e varias pioram esta maquina; ficam na tela inicial do launcher.

## 3. Persistencia e aplicacao no inicio
- Arquivo: `%LOCALAPPDATA%\VIctory\menu-settings.txt` (`VICTORY_MENU_FILE` troca), `CHAVE=valor`, valor vazio = remover a variavel. Cada mudanca e gravada na hora (escrita atomica via `.tmp` + rename; sem linhas = sem arquivo).
- No inicio de `freak run|warm|shaders` as linhas da lista `KEYS` (so as das linhas do menu; teste garante) sao aplicadas POR CIMA do ambiente que o `Play-Freak.cmd`/launcher fez.
  Valores nao imprimiveis ou longos sao ignorados; `PATH` etc. nunca. A linha `In-game menu overrides applied ...` vai para o log. O ambiente e alterado antes de qualquer thread nossa.
- **RESET IN-GAME OVERRIDES**: arquiva o arquivo (`menu-settings.<segundos>.bak`, nada e apagado), as linhas voltam ao que o ambiente do launcher tinha (valores originais guardados em `menu_settings::original`) e as linhas ao vivo mudam na hora.

## 4. Convivencia com o launcher (decisao: menu F1 > tela inicial)
- Precedencia: **menu F1 > tela inicial (`launcher-env.cmd`) > padroes do `Play-Freak.cmd`**. Documentada em `launcher\CONTRACT.md` (secao final) e `README-FREAKSHOW.md`.
- `Freak-Launcher.ps1` (aba PLAY, coluna da direita): linha **`In-game menu overrides: N`** (chaves distintas; 0 sem arquivo; fica amarela e diz "they win over this screen" quando N>0) com botao
  **`Clear in-game overrides`** (so aparece com N>0; pergunta, depois MOVE o arquivo para `menu-settings.<segundos>.bak`; nada e apagado) e botao de informacao. **PLAY nao mexe no arquivo.**
  `-Check` passou (143 opcoes); o layout foi conferido com `FREAK_UI_DUMP`/`FREAK_UI_SHOT` e um arquivo de teste na pasta temporaria (4 tamanhos de janela, sem sobreposicao; `launcher-state.ini` e `launcher-env.cmd` intactos).
- Risco aceito: o launcher nao le o arquivo para mostrar o valor efetivo das opcoes; uma opcao da tela inicial pode "nao pegar" se a linha correspondente esta no arquivo (por isso o aviso amarelo com N).

## 5. Custo quando fechado
- Uma thread (`settings menu keys`) olha SO o F1 a cada 25 ms (uma chamada `GetForegroundWindow`/`GetAsyncKeyState`: ordem de microssegundos; nao medido) e passa a 10 ms/7 teclas so com o menu aberto.
- Por quadro: `menu.frame()` = uma carga atomica (`PENDING`) e uma checagem de `closing`; `menu.draw()` sai na primeira linha. Nada e alocado ou desenhado antes da primeira abertura (os buffers nascem no primeiro desenho).
- O titulo so deixa de ver teclado/mouse com o menu aberto (ou com MOUSE AND KEYBOARD desligado de proposito).

## 6. Build e testes
- Jogo e cargo/rustc fechados (`tasklist`: nada) antes do build e dos testes. Build unico: `tools\Build-Native.cmd play` (skylake) -> `bin\freak-play.exe`; copia anterior em `%LOCALAPPDATA%\Temp\r7orig\freak-play.exe.bak`. Outros exes e `target*` nao tocados (o `cargo test/check` usou `target\` normalmente).
- `cargo test -p victory-gpu` (com e sem `--features diagnostics`): so as 2 falhas antigas conhecidas (`indirect::tests::host_list_budget_starts_empty_at_each_submission`, `warp_batch_charges_every_execution`); com `diagnostics` 428 ok (inclui 14 testes de `host::menu::tests` e 4 de `menu_settings::tests`), sem 360 ok.
  `-p victory-hle`: 153 ok (inclui `key_vks` com `0xNN`). `-p victory --features play --bin freak`: 10 ok. `cargo xtask policy`: `asset policy: 290 files ok`. `Freak-Launcher.ps1 -Check`: OK.
- Resultado do build: ver o fim deste arquivo.

## 7. Riscos
- **Nunca rodou no jogo**: o desenho (copia para o swap chain), o ClipCursor liberado/recolocado, a thread de teclas e o `bindings()` recarregavel sao codigo novo; o desenho e a copia sao o mesmo do painel F3 (mesmo estado de recurso `COPY_DEST`), mas nao foi visto em tela.
- `bindings()` agora vaza uma copia pequena (algumas centenas de bytes) a cada mudanca de tecla no menu (e relido sob um `Mutex` a cada leitura do poll de 8 ms): custo desprezivel, nao medido.
- Variaveis lidas no inicio (quase todas) so mudam no proximo inicio; `FRAME RATE CAP` com 60/120 so ajuda quem ja passa de 30 fps (aqui 9-11 fps).
- `SERIES X PICTURE` e `SERIES S PICTURE` seguem os riscos da rodada 6 (1440p alto; 0.5/0.58 sem teste); `EARLY DEPTH` invalida o cache de shaders (primeiro inicio longo).
- O botao PLAY do launcher regrava `MouseSensitivity` & cia no `input.ini` (sobrescreve a sensibilidade ajustada no menu).
- F1 com o jogo em primeiro plano abre o menu mesmo no titulo; Esc fecha (a tecla fica retida do jogo ate soltar, no maximo 1,5 s).
- `MOUSE CAPTURE` do clone usa `captured_mouse_delta`; aqui continua so o `ClipCursor` (rodada 6).

## 8. So da para verificar rodando (nao verificado)
F1 abrir/fechar com o jogo em primeiro plano; a caixa legivel (escala `altura/540`, cinza visivel em SDR/HDR); STATS PANEL e FPS AT THE TOP ao vivo; MOUSE AND KEYBOARD ao vivo (pad substituto some/volta);
o cursor livre com o menu aberto e o clip do MOUSE CAPTURE voltando ao fechar; Esc/Enter nao virarem botao do jogo ao fechar; KEY BINDINGS (tecla gravada, usada na hora); CONSOLE e as linhas de imagem refletindo no proximo inicio;
`menu-settings.txt` aplicado no log (`In-game menu overrides applied ...`); RESET voltando as linhas; custo zero visivel com o menu fechado (F3 antes/depois).
Ordem sugerida: abrir/fechar F1 -> STATS PANEL/FPS AT THE TOP -> MOUSE AND KEYBOARD -> KEY BINDINGS -> uma linha `*` (ex.: FOG CAP) e reiniciar -> RESET.

## Resultado do build (28/11/2026)
`tools\Build-Native.cmd play`: ok em 3 min 42 s, `bin\freak-play.exe` 12.399.104 B (antes 12.311.552 B; copia anterior em `%LOCALAPPDATA%\Temp\r7orig\freak-play.exe.bak`). O binario contem as strings do menu (conferido por busca de bytes). Nao executado.
