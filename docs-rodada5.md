# Rodada 5: itens de CPU/copias/submissao do VIctory-NVIDIA "novo"

Fonte (so leitura): `..\VIctory-NVIDIA-novo` (63b902f). Analise: `docs-victory-nvidia-novo.md`. Tudo abaixo nasce DESLIGADO
(padrao = comportamento anterior) atras de `VICTORY_*`. Nada foi executado no jogo; os numeros de ganho sao do AUTOR
(outras maquinas), NAO medidos aqui. Backups: `%LOCALAPPDATA%\Temp\r5orig\*.orig` e `freak-play.exe.bak`.
DLSS/Streamline/FG/menu F1/launcher dele: nao portados (decisao do coordenador: vem em outra rodada).

| # | Variavel | Arquivos | O que faz | Valor recomendado (autor) | Risco | Estado |
|---|---|---|---|---|---|---|
| 1 | `VICTORY_WC_NO_BACK=1` + `VICTORY_WC_NO_BACK_MIN_KB=1024` | `shadow.rs` (registro de regioes write-combined, `gpu_writes`, `back_line`), `lib.rs`, `watch.rs` (`title_memory_freed`), `victory-hle/modules/xmem.rs` | Copias de >= 1 MB de memoria write-combined (0x400) nao voltam do cartao para a memoria do jogo | `1` e `1024` (sem o minimo as cutscenes escurecem) | medio (cena escura, exposicao errada, flicker) | compilou |
| 2 | `VICTORY_DSTORAGE_PRIORITY` (-2..2), `VICTORY_DSTORAGE_WORKERS` | `victory-hle/modules/dstorage.rs` | Workers de streaming abaixo da prioridade normal / numero configuravel | prioridade `-1` (padrao nosso 0); workers: vazio (6) ou 3 a testar | baixo | compilou |
| 3a | wake seletivo em `shadow::wide` | `shadow.rs` | JA EXISTIA no codigo (comentario 8c1fa5d), sem variavel; nada a fazer | - | - | ja presente |
| 3b | `VICTORY_FRESH_OPEN=1` | `host.rs` (`leave_open`, `close_if_left_open`, `still_left_open`, contador de chamadas do titulo), `list.rs` (`host_list` conta, `host_list_held`, reset sem contar) | Lista nova do host fica aberta; o Reset do jogo pula o Reset D3D12 | `1` (autor: ~1 ms/quadro) | baixo-medio (ciclo de vida de lista) | compilou |
| 3c | `VICTORY_BATCH_REUSE=1` | `host.rs` (`SPARE_BATCH`, `Batch::reused/give_back`) | `Batch` por thread reaproveitado entre as ~28 submissoes/quadro | `1` (autor: ~2% da thread) | baixo | compilou. SO a parte de reuso; o "copy_spans" unico (refactor de 3 percursos) NAO foi portado |
| 4 | `VICTORY_TEXSPK_PASS_MS=<ms>` | `draw.rs` (`texspk_pass_ms`, `pass_span_left`, contadores por quadro + teste) | Teto por quadro (soma das execucoes) da passada de texturas por indice | `8` (autor, RTX 4090) | baixo-medio (textura atrasa >=1 quadro) | compilou |
| 5a | `VICTORY_QUEUE_MARKS=1` | `descriptor/host.rs` (`Queued` ganha marcas de write; `queue_texture`, filtro de stale) | Notas que nao mudam nada nao pegam o lock da fila de texturas (implica o bitmap `QUEUED_BITMAP`) | `1` so se o log mostrar espera de lock | baixo-medio | compilou (sem os contadores `not_taken` do autor) |
| 5b | `VICTORY_QUEUE_BATCH=1` | `draw.rs` (`Tells`, `queue_batch`), `descriptor/host.rs` (`Told`, `texture_slots_told`, `texture_slots_due_known`) | A passada conta os slots para a fila de 16 em 16 num so lock e le o `checked` junto com os slots devidos | `1` junto com 5a | baixo-medio | compilou |
| 6 | `VICTORY_SOFT_VIEWS=copies` | - | NAO portado | - | alto | ver abaixo |
| 7a | `VICTORY_VRAM_BUDGET_MB` | `host.rs` (`vram_budget_cap`, `video_memory`) | Limita o orcamento de VRAM usado para dimensionar filas/copias | ~7000 em 8 GB (a testar) | baixo | compilou |
| 7b | `SLOT_EVICT*`, `ALLOCATOR_TRIM*`, `BUDGET_PACK`, `LIST_POOL_IDLE_S` | - | NAO portados | - | medio | ver abaixo |
| 8a | `VICTORY_PASSES_HOT=<us>` | `shadow.rs` (`Workers.hot/busy_at`, `hot()`, `stay_awake`, laco dos workers), `host.rs` (`let _hot`) | Helpers ficam acordados durante a preparacao da submissao | nao usar em 6c/6t (autor avisa que piora com threads > nucleos) | medio | compilou, desligado |
| 8b | `VICTORY_LEAVE_OUT=<hashes>` | `pipeline/make.rs` | Pipelines com esses hashes sao puladas (perde defrag de decals/heat-haze) | `02384a60fda6f2d0,731a39171b568298` so em PC limitado pela GPU | medio (perde efeitos) | compilou, desligado |
| 8c | PORT_CONSTANTS | - | JA EXISTE (`PATCH_CONSTANTES`/`VICTORY_PORT_CONSTANTS`, options.json); nada novo | desligado (piora a GPU aqui) | - | ja presente |

## Variaveis que ja existem (so catalogo)
`TEXTURE_STAGE_MS=16`, `TEXTURE_CATCHUP=0`, `RIPE_BLOCKS=0` foram adicionadas ao `options-extra.json` (no preset "performance",
nivel basic). `POOL_SMALL=0`, `SYNC_FINE=1`, `CARD_BUFFERS_MIN_KB=64` ja estao no `options.json`, que NAO pode ser editado nesta
rodada: o autor usa esses valores, mas eles continuam como estao ali (POOL_SMALL=1 aprovado, SYNC_FINE vazio, CARD_BUFFERS_MIN_KB=1024
aprovado). Para entrar no "performance" alguem precisa editar `options.json` (SYNC_FINE=1 tem `presets` ausente; basta adicionar).

## Catalogo (`launcher\options-extra.json`)
Adicionadas 19 opcoes (-Check: 127 opcoes, 40 do extra). Ids: wc_no_back, wc_no_back_min_kb, dstorage_priority, dstorage_workers,
texture_stage_ms, texture_catchup, ripe_blocks, texspk_pass_ms, queue_marks, queue_batch, fresh_open, batch_reuse, vram_budget_mb,
passes_hot, leave_out. No preset "performance": wc_no_back=1, wc_no_back_min_kb=1024, dstorage_priority=-1, texture_stage_ms=16,
texture_catchup=0, ripe_blocks=0. "balanced" nao mudou (todo valor = padrao anterior). Risco medio/alto: desligado em todos.
Campo `hardware`: highcpu (queue_marks/batch, passes_hot), lowvram (vram_budget_mb), nvidia (leave_out), any (resto).
Variaveis cmd com padrao: nenhuma nova precisa de default no `Play-Freak.cmd` (todas sao `VICTORY_*` lidas direto; vazio = padrao do codigo).

## NAO portado e por que
- **SOFT_VIEWS=copies** (fb838e8: xmem +616, watch +273, host +101...): ~956 linhas que mexem em mapeamento de views do jogo (falha de pagina materializa); o autor so mediu o custo eliminado, e o LAZY_VIEWS anterior rodou a 2 fps. Nao viavel de forma segura nesta rodada sem teste no jogo; fica para uma rodada propria.
- **LAZY_VIEWS**: o autor mesmo diz para nao usar (2 fps); depende do mesmo codigo do SOFT_VIEWS.
- **WC_BAR**: experimento que usa VRAM (8 GB); a analise mandou omitir. **ASYNC_QUEUE=plan**: so planeja (modulo `two_queues.rs` de ~460 linhas), sem nenhum efeito de FPS; nao portado.
- **Memory stack** (SLOT_EVICT, ALLOCATOR_TRIM, BUDGET_PACK, LIST_POOL_IDLE_S; codigo GPL do skornuta): espalhado em `resource.rs`, `descriptor.rs`, `host.rs`, `list.rs` com mudancas de campos (alocadores com timestamp, `retire`, `Spare::trim`); so portei o `VRAM_BUDGET_MB`. O resto exige rodada propria (nao e gargalo de CPU).
- **QUEUE_BATCH/MARKS**: sem os contadores de lock "not taken" do autor, e `note_served` (nao existe aqui).
- **BATCH_REUSE**: sem o `copy_spans` unico. **HEAP_SYNC_FIRST**, **INDIRECT_MERGE**, **FAULT_UNLOCKED/GUARD_HOT**: fora do pedido.
- Nada de DLSS/Streamline/FG/menu/launcher.

## Verificacao
Ver o fim deste arquivo (build e testes).

### Build e testes (28/11/2026)
- Jogo e cargo/rustc fechados antes (tasklist). Build unico: `tools\Build-Native.cmd play` (feature play, skylake, target-play-nativo) -> `bin\freak-play.exe` (12.282.368 B). Copia anterior: `%LOCALAPPDATA%\Temp\r5orig\freak-play.exe.bak`. Outros exes e `target*` intocados.
- `cargo test -p victory-gpu`: 355 ok, 2 falhas antigas conhecidas (`host_list_budget_starts_empty_at_each_submission`, `warp_batch_charges_every_execution`). Em execucao paralela, `watch::tests::nothing_is_guarded_between_our_forgetting_it_and_its_unmapping` falhou uma vez (estado global compartilhado); passa isolado e com `--test-threads=1` (nao ligado ao codigo novo, que so adiciona uma chamada a `write_combined_freed`). `victory-hle`: tudo ok.
- `Freak-Launcher.ps1 -Check`: OK, 127 opcoes (40 do extra).
- NADA foi testado no jogo. Ordem sugerida de teste (uma por rodada, F3 `ms/frame`, "preparing", "copying back"): WC_NO_BACK+MIN_KB, DSTORAGE_PRIORITY, TEXTURE_STAGE_MS=16/CATCHUP=0/RIPE_BLOCKS=0, FRESH_OPEN, BATCH_REUSE, TEXSPK_PASS_MS=8, QUEUE_MARKS+BATCH.
