# Rodada 6: fases 0, 1 e 3 do menu do VIctory-NVIDIA (opcoes pela tela inicial do launcher)

Fonte (so leitura, nunca executada): `..\VIctory-NVIDIA-novo` (63b902f). Plano: `docs-menu-nvidia.md`. O menu F1 NAO foi recriado (a tela
inicial do launcher e a unica fonte de configuracao). Tudo nasce DESLIGADO atras de `VICTORY_*` com os mesmos nomes do repositorio.
Nada foi executado no jogo; ganhos citados sao do AUTOR. Backups: `%LOCALAPPDATA%\Temp\r6orig\` (`*.orig` e `freak-play.exe.bak`).

| # | Item (rotulo do menu) | Variavel | Arquivos | Compilou | Risco | Ganho/efeito |
|---|---|---|---|---|---|---|
| 1 | FULLSCREEN (NO BORDER) | `VICTORY_FULLSCREEN=1` (+ `VICTORY_FULLSCREEN_RES=WxH`) | `victory-hle/modules/lifecycle.rs` (`fullscreen()`, chamada na criacao da janela) | sim | baixo | janela sem borda sobre a tela; sem ganho de FPS |
| 2 | ENGLISH KEYBOARD | `VICTORY_IME_ENGLISH=1` | `lifecycle.rs` (`english_input()`: criacao e `WM_SETFOCUS`) | sim | baixo | layout en-US (so se instalado; avisa no log) |
| 3 | FRAME RATE CAP (`_US`) | `VICTORY_FRAME_INTERVAL_US=<us>` (1000..1000000) | `victory-gpu/src/frame.rs` (`asked_us`) | sim | medio | so o NOSSO relogio (nao patcha o exe); `_MS` ganha se os dois existirem |
| 4 | FPS AT THE TOP | `VICTORY_FPS_LINE=1` | `victory-gpu/src/host/panel.rs` (modo `LINE`) | sim | baixo | caixa pequena "FPS: x  y MS" no canto; desligado = custo zero (OnceLock lido uma vez, F3 e painel como antes) |
| 5 | MOUSE CAPTURE | `VICTORY_MOUSE_CAPTURE=1` | `lifecycle.rs` (`capture_mouse`, ClipCursor), `victory-hle/Cargo.toml` (+feature `Win32_Graphics_Gdi`) | sim | baixo-medio | prende o cursor na area da janela enquanto ela e a de frente |
| 6 | SERIES X/S PICTURE "1080P TO 1440P" | `VICTORY_NATIVE_1440P=1` / `VICTORY_RENDER_1080P=1` | novo `victory-loader/src/output_1440p.rs`, `lib.rs`, `apps/victory/src/run.rs` | sim (teste com o exe real passou) | ALTO | saida 2560x1440 (cena 1440p ou 1080p); so perfil Series X |
| 7 | REFLECTION ESTIMATE | `VICTORY_AMBIENT_SPECULAR=<parcela>[,<ceu>]` | `victory-gpu/src/ambient.rs`, `draw.rs` | sim | medio | reflexos sem raios deixam de ser azuis/claros demais; custo do autor < 0,15 ms de GPU |
| 8 | EARLY DEPTH TEST | `VICTORY_EARLY_DEPTH=1` | `victory-shader/src/emit/{mod,lower,shader}.rs`, `victory-gpu/src/{shader_cache,queue}.rs` | sim | medio | **invalida o cache de shaders** (`shader_cache: true`); corrige profundidade/velocidade falsas da passada transparente |
| - | WATER LIGHT / HEAT HAZE | `VICTORY_WATER_SKIP` (inverso) / `VICTORY_LEAVE_OUT` | ja existiam | - | - | ver abaixo |

## O que cada porte faz (e onde diverge do original)
1. **FULLSCREEN**: copiado de `lifecycle.rs:108-124` do autor; WS_POPUP + SetWindowPos no tamanho da tela primaria, depois de nosso `fit()`.
2. **ENGLISH KEYBOARD**: copiado (`ActivateKeyboardLayout` en-US 0x0409 achada em `GetKeyboardLayoutList`), na criacao da janela e no foco.
3. **`_US`**: mesma semantica do autor (`frame.rs:70-100`): so `frame.rs` do gpu; NAO muda o limite de 30 do titulo (para isso use `_MS`, que patcha o exe).
   Precedencia: `_MS` > `_US` > pedido do titulo. Fora de 1000..1000000: ignorado com aviso no log.
4. **FPS AT THE TOP**: em vez do buffer do autor, um 4o modo `LINE` do `panel.rs`. Com `VICTORY_FPS_LINE=1` e painel desligado o modo inicial e `LINE`:
   so conta quadros (sem contadores, memoria, nucleos) e desenha uma caixa de 236x24 (2x em 4K) pela mesma copia do painel. F3 cicla
   LINE -> compacto -> detalhe -> LINE (sem a variavel: OFF -> compacto -> detalhe -> OFF, como antes). `VICTORY_PANEL=1` continua igual. Nao e "ao vivo"
   (so pela variavel).
5. **MOUSE CAPTURE**: o autor tem fonte de mouse propria (`captured_mouse_delta`, `gameinput.rs:1310`). O nosso `gameinput.rs` ja faz o mouse como
   stick direito (cursor escondido, recentralizado, F4, Alt solta). Portei SO o `ClipCursor` (liga em ativar/foco/mover/redimensionar, solta em
   perder foco/minimizar/destruir), sem o delta e sem `VICTORY_MOUSE_WARP`. Limitacao: Alt solta o stick, mas nao solta o clip; com F4 desligado o cursor
   fica preso ate trocar de janela.
6. **1440p**: o autor patcha os bytes do exe ANTES de mapear (`native_1440p::prepare`). Aqui os mesmos 4 lugares sao patchados EM MEMORIA depois do
   mapeamento e antes de qualquer codigo do titulo (mesmo estilo de `hooks.rs`/`frame_rate.rs`): modo SDR @0x615c100 (tabela 720/936/1080/1440/2160;
   verificado contra o exe real: 3840x2160 e a ultima entrada, hash BLAKE3 bate), reserva de scanout @0x247ad4a (64 MiB -> 30 MiB, calculado por
   `scanout_pool`; a formula reproduz os 64 MiB originais do 4K), escala temporal @0x28f1e7e (2/3 -> 1.0 ou 0.75) e carga do viewport da UI @0x58048d4.
   Nada e escrito se o modo, a reserva e a carga do viewport nao forem os de fabrica. **Conflitos tratados:** (a) so Series X (com `--console series-s` e
   ignorado com uma linha no log; nunca escala 1.0 na Series S); (b) se `VICTORY_RENDER_SCALE`/`OWN_UPSCALER` ja mudaram o float 0x28f1e7e, esta
   parte da escala e deixada como esta (RENDER_SCALE vence) e o resto do patch continua; (c) nao toca nas constantes do FSR nem em 0x7e9421.
   `RENDER_1080P` vence `NATIVE_1440P`. Testes: `output_1440p::tests::*` (o segundo le `..\game_scarlett_master.exe` se existir; passou). Para o launcher:
   a opcao exige `CONSOLA=series-x` (padrao do cmd e `series-s`; ver "Para o launcher").
7. **REFLECTION ESTIMATE**: commit 2db59d4 do autor aplicado como patch (`ambient.rs` +255, `draw.rs` +76, ~330 linhas): papel novo `Role::Miss`
   (`CS_RayMiss_<hash>_`, sem Volumetrics), shader HLSL `reflect_light`, contadores e linha de log a cada 10 s. Adaptacoes: o ganho de
   `Role::Miss` so roda se `VICTORY_AMBIENT_SPECULAR` estiver definido (e `builder_runs()` desligado); `words[6..7]` agora usam `depth_size`
   (a profundidade da Miss tem o tamanho da imagem toda, a luz tem metade); o gancho do dispatch indireto foi simplificado (nosso `draw.rs` nao tem
   `unsettle_indirect`/`joined`: a execucao indireta roda na hora). Valores: `1` (so estimativa), `0.6`, `0.6,0.25`.
8. **EARLY DEPTH**: commit 41b4a05 aplicado como patch (+249 linhas em 5 arquivos). A chave do cache de shaders so inclui a opcao enquanto ela esta
   ligada, entao as traducoes antigas continuam validas com ela desligada. Ligada: todo pixel program e retraduzido no proximo inicio (primeira partida
   LONGA; rode `victory preload`/aquecimento antes). Nao verificado na imagem.

## Water light e heat haze: acessiveis?
- **WATER LIGHT** (menu do autor: ON = ligado, `VICTORY_WATER_LIGHT=0` desliga): no nosso codigo e o inverso, `VICTORY_WATER_SKIP=1` deixa de fora os shaders
  `5dc3b25986622949`/`6f225b641c5b0708` em host de ondas de 32 lanes (`pipeline/make.rs:63-96`). Ja esta em `launcher/options.json` (`water_skip`,
  tab fixes, grupo light, shader_cache true). Para o rotulo "WATER LIGHT ON" = SKIP vazio, OFF = SKIP=1. NAO temos `VICTORY_LOOPS_WAVE`/`LDS_FIRST_INIT`
  (correcoes de tradutor do autor): "ON" aqui ainda pode dar blocos escuros.
- **HEAT HAZE AND DECAL DEFRAG** (menu do autor: LEFT OUT = hashes `02384a60fda6f2d0,731a39171b568298`): `VICTORY_LEAVE_OUT=<hashes>` em
  `pipeline/make.rs:74-93`, ja no catalogo (`options-extra.json`, id `leave_out`, tab advanced). Nosso padrao e RUN (nada fora).

## Para o launcher / Play-Freak.cmd (nao editados)
Todas as variaveis novas sao `VICTORY_*` lidas direto; o `launcher-env.cmd` as escreve como qualquer outra e valor vazio = nao definida. Marcar `"available": true`:
`VICTORY_FULLSCREEN`, `VICTORY_FULLSCREEN_RES`, `VICTORY_IME_ENGLISH`, `VICTORY_FRAME_INTERVAL_US`, `VICTORY_FPS_LINE`, `VICTORY_MOUSE_CAPTURE`,
`VICTORY_NATIVE_1440P`, `VICTORY_RENDER_1080P`, `VICTORY_AMBIENT_SPECULAR`, `VICTORY_EARLY_DEPTH` (e as ja existentes `VICTORY_WATER_SKIP`, `VICTORY_LEAVE_OUT`,
`VICTORY_FRAME_INTERVAL_MS`). Tratamento no cmd/launcher:
- `VICTORY_NATIVE_1440P` e `VICTORY_RENDER_1080P` so valem com `CONSOLA=series-x` (o cmd usa `series-s` por padrao e o jogo ignora com aviso). O launcher deve
  forcar/avisar `CONSOLA=series-x` quando uma delas estiver ligada, e nao combinar com `ESCALA` (RENDER_SCALE) sem entender: a escala relativa vira sobre 1440p.
  Series X reconstroi pipelines no primeiro inicio.
- `VICTORY_EARLY_DEPTH=1`: primeiro inicio longo (retraducao); o cmd de aquecimento (`:warm`) deve rodar de novo.
- `VICTORY_AMBIENT_SPECULAR` so tem efeito com o builder de raios desligado (padrao) e funciona com ou sem `VICTORY_AMBIENT`.
- `VICTORY_FPS_LINE` e `VICTORY_PANEL` independentes: com `VICTORY_PANEL=1` o painel compacto vence.
- Nenhuma variavel precisa de default no `Play-Freak.cmd`.

## NAO portado (e por que)
- **Menu F1, SAVE/RESTART/RESET/PRELOAD, EXPORT/IMPORT SAVE**: fora do pedido (a tela inicial do launcher e a fonte).
- **FPS AT THE TOP "ao vivo"**: aqui so por variavel.
- **MOUSE CAPTURE como fonte de delta / `VICTORY_MOUSE_WARP`**: o mouse ja e tratado por `gameinput.rs`; duplicar mudaria a mira.
- **1440p na Series S**: o patch do autor mexe no ramo temporal da Series X; na Series S o titulo usa FSR (renderer 7), e nao se verificou qual entrada da
  tabela de modos ela usa. "1080p para 1440p" na Series S ja se faz com `ESCALA=0.75` (a constante FSR de 0.75 existe) se a saida dela for 1440p (nao medido).
- **DLSS, Streamline, Frame Generation, MFG Unlocker, launcher do autor, warm-up restart, download automatico**: fora do pedido.
- **`VICTORY_WATER_LIGHT`** como nome: mantivemos `VICTORY_WATER_SKIP` (inverso) para nao quebrar o catalogo.

## Verificacao (28/11/2026)
- Jogo e cargo/rustc fechados antes (tasklist). Build unico: `tools\Build-Native.cmd play` (skylake) -> `bin\freak-play.exe`; copia anterior em
  `%LOCALAPPDATA%\Temp\r6orig\freak-play.exe.bak`. Outros exes e `target*` (alem do uso normal de `target\` pelo `cargo test`) nao tocados.
- Testes: ver bloco "Resultado dos testes" no fim (preenchido apos a execucao).
- `Freak-Launcher.ps1 -Check`: OK com as 10 opcoes novas no `options-extra.json` (so leitura do launcher).
- NADA foi testado no jogo. Ordem sugerida: FPS_LINE e FULLSCREEN (so aparencia), ENGLISH_KEYBOARD, MOUSE_CAPTURE, depois AMBIENT_SPECULAR (log a cada 10 s
  diz se rodou), depois EARLY_DEPTH (com retraducao), por ultimo 1440p (Series X, alto risco).

### Resultado dos testes e do build
- Build `tools\Build-Native.cmd play`: ok, `bin\freak-play.exe` 12.311.552 B (antes 12.282.368 B, copia em `Temp\r6orig\freak-play.exe.bak`).
- `cargo test -p victory-gpu`: 356 ok, 2 falhas antigas conhecidas (`host_list_budget_starts_empty_at_each_submission`, `warp_batch_charges_every_execution`);
  inclui `ambient::tests::specular_settings` e o teste de papeis (`CS_RayMiss`). `-p victory-hle`: 153 ok. `-p victory-loader`: 51 ok + testes de integracao
  (inclui `output_1440p::tests::*`, com o exe real). `-p victory-shader`: 283 ok (inclui os dois testes de early depth, validados com o dxil.dll).
- `apps/victory` (`tests/census.rs`) nao compila em `cargo test` por `CARGO_BIN_EXE_victory` (o binario se chama `freak`): falha antiga, nao ligada a esta rodada.
- `cargo xtask policy`: `asset policy: 286 files ok`.
