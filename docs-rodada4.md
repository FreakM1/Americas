# Rodada 4: o que foi portado, o que nao foi

Tudo abaixo nasce DESLIGADO (comportamento igual ao anterior) atras de uma variavel `VICTORY_*`. Nada foi executado no jogo:
so compilou (`cargo check`, e builds `diag` normal e nativo, ver fim). Os efeitos esperados vem do autor de cada fork
(outras maquinas) ou sao estimativa; NADA foi medido aqui. Backups dos arquivos antes da edicao: `%LOCALAPPDATA%\Temp\r4orig\*.orig`
(`<crate>--<caminho com __>.orig`; victory-shader nao foi tocado).

Opcoes para o launcher: `launcher\options-extra.json` (mesmo esquema do options.json + campo `hardware`).

## Portado (compila)

| Item | Variavel | Origem | Efeito esperado | Risco |
|---|---|---|---|---|
| PORT_2 DESCRIPTORS | `VICTORY_PORT_DESCRIPTORS=1` (+`_CHECK`, `_EVERY`) | Belobug | Patcha 6 stores do exe (bytes verificados, recusa se diferirem) e `sync_heaps` le so os slots marcados; deve cortar a thread `victory-heap-sync` (15 ms) | ALTO: stub errado corrompe descritores. Sintoma: log "a view record that no store told of" subindo, imagem quebrada, device removed. Voltar a 0 |
| PORT_7 parte 1 | `VICTORY_PORT_JOURNAL_HEAPS=1` | Belobug/sley P6 | Rodada dos registros dos heaps pedida no submit do jogo; menos espera da thread que submete | Medio (ordem/visibilidade de descritores). Junto com PORT_2 |
| Bitmap Queued | `VICTORY_QUEUED_BITMAP=1` | Belobug 8 | Menos lock da fila de texturas | Baixo |
| PLACED_READERS | `VICTORY_PLACED_READERS=1` | Belobug 11a | `read_by` so conta leitores depois da copia colocada | Medio (corrupcao silenciosa se errado) |
| FILL_TITLE=2 | `VICTORY_FILL_TITLE=2` | Belobug 11b | Fills pequenos nao bloqueiam | Medio (pode ler constante velha) |
| Chave do cache por versao | `VICTORY_SHADER_KEY=version` | Belobug 14 | Editar o tradutor deixa de invalidar o cache; subir `TRANSLATOR_VERSION` (em `shader_cache.rs`) a mao quando a saida mudar | Baixo; trocar a chave retraduz tudo uma vez |
| FRAME_INTERVAL_MS / TITLE_FPS | `VICTORY_FRAME_INTERVAL_MS`, `VICTORY_TITLE_FPS`, (`VICTORY_TIMER_LOG=1`) | Belobug | Relogio de quadro proprio e limite de FPS do jogo (patch de bytes). So para PC acima de 30 fps | Medio (patch de bytes, recusa se nao bater) |
| CACHE_CORES / LANE_CORE | `VICTORY_CACHE_CORES=1`, `VICTORY_LANE_CORE=1` | Belobug | Threads no complexo de maior cache (X3D); nucleo exclusivo para o submit. LANE_CORE PIORA 6c/6t | Baixo; padrao DESLIGADO (no Belobug CACHE_CORES e ligado) |
| D3D12_ADAPTER | `VICTORY_D3D12_ADAPTER=auto\|indice\|nome` | Belobug | Escolhe a GPU (notebook iGPU+dGPU) | Baixo |
| SHORT_REMAP_LOCK | `VICTORY_SHORT_REMAP_LOCK=1` | kelvaroq 0004 | Copia a textura e solta o lock de remapeamento antes de hash/detile | Baixo-medio (uma copia a mais) |
| PIPELINE_WAIT_ONCE_MS | `VICTORY_PIPELINE_WAIT_ONCE_MS=<ms>` | kelvaroq 0016 | Orcamento separado so para os pipelines do bake; permite baixar `VICTORY_PIPELINE_WAIT_MS` (kelvaroq usa 4 ms contra nosso 500/10000) sem perder o bake | Baixo |
| PIPELINE_CATCH | `VICTORY_PIPELINE_CATCH=1` | sley P12 | Panico do tradutor vira "sem pipeline" e nao pendura a fila (hash `02384a60...` Defrag) | Baixo |
| WIDE_THREADS | `VICTORY_WIDE_THREADS=n` | sley P15 | Contagem das threads de apoio por variavel (antes fixo 2 no i5) | Nenhum |
| ALIAS_HOLD | `VICTORY_ALIAS_HOLD=1` | sley P10 | Segura a textura alias enquanto a copia a usa (corrige uso apos liberar) | Baixo |
| CARD_TOUCHED_LIST | `VICTORY_CARD_TOUCHED_LIST=1` | sley P9 | `card_dirty` so olha copias tocadas. Ganho ~0 com poucas copias | Baixo |
| TEXTURE_READY | `VICTORY_TEXTURE_READY=1` (+`VICTORY_LEVELS_ON_DEMAND=1`) | sley P2 etapa A | Upload esparso espera o refresh da propria textura; 1a carga preenche paginas mapeadas (era a causa de textura preta com levels on demand) | Medio (toca barreiras de upload). A etapa B (`streamed_mip_levels`) NAO foi portada |

Ja existiam (rodadas 1-3) e estao em `options.json`: OTIM_SPANS, OTIM_SYNC, OTIM_RETIRED, VICTORY_SYNC_FINE, VICTORY_FRONT_PLAN,
VICTORY_TEXTURE_LOOK_MS, VICTORY_AMBIENT_SETTLE. O `Made` com 16384 travas (Belobug 9) ja estava no codigo, sem chave.

Observacao importante: editei `shader_cache.rs` (entra no hash do tradutor, `build.rs`), entao **o cache de shaders e invalidado
uma vez** na primeira partida com os novos binarios (traducao longa). Evitei de proposito mexer em `victory-shader`.

## NAO portado (e por que)

- **PORT_6 completo** (watch.rs +1850 linhas, RwLock/claims): risco ALTO de corrupcao de memoria; precisa de rodada propria e teste.
- **PORT_7 parte 2** (journal em 64 shards, watch.rs): idem.
- **SHOW_NEW_LATER** (Belobug 10): mexe no caminho quente de `make` e `pool.rs`, interage com `neutral()`/bake/`keep_shown`; nao arrisquei sem teste. Candidato a proxima rodada se ainda houver device removed.
- **Upload de textura no prelude** (Belobug 13): conflita com BAKE_UPLOAD/flush_for_bake nossos. Nao portado.
- **LDS_FLAGS e demais melhorias do tradutor** (Belobug 15, `lower.rs` diverge 991 linhas), **WAVE_PAIRS** (8gb 2), **P11 (sley: SDWA sext, f16, uitofp)**, kelvaroq 0033 (`WAVE_ZERO_MASK`): invalidam cache e exigem `translate --validate`; nao feitos.
- **sley P7** (row runs de detile), **P13** (flush de video THIN), **P14** (biblioteca de pipelines "store later"), **P1/P3/P4/P5**: ja portados em rodadas anteriores (WATER_XOR, HEAP_RECHECK_FOREVER, TYPED_STORE_CHECK, NULL_CBV). P7/P13/P14 nao foram feitos nesta rodada.
- **8gb**: HEAP_WORKER, TEXTURE_DROP_MIPS, INDIRECT_GATHER, ALIAS_ONCE, MESH_LINK, guardas `unlike()` com base de nivel: nao portados (risco alto/sem ganho de CPU).
- **Belobug 15/outros**: `SWEEP_PER_HEAP`, `FALLBACK_HEAPS`, `METER_THREAD`, `UNWIND_CHECKS` (crash.rs), `merge_under_writes`, painel F3 sem `diagnostics`: nao feitos nesta rodada.
- **Outro PC AMD**: `COMPILER_GUARD`/`WARM_BAD`, FSR/FidelityFX, `VICTORY_OUTPUT`/`VICTORY_UPSCALER` (resolution.rs): nao portados; so documentados (precisam de DLL AMD e de patches de bytes adicionais).
- **Nao portar** (sem ganho comprovado, conforme analise): TEXTURE_STORE, GUARD_HOT, UP_QUEUE, JOIN_BARRIERS, ASK_NORESET, ASK_SPREAD.
- **kelvaroq**: li os nomes e as chaves dos 62 patches e os pequenos em detalhe (0004, 0014, 0016, 0020, 0033, 0035). Portei 0004 e 0016; 0014 e so o padrao
  de `VICTORY_TEXTURE_NO_WAIT=1` (ja existe, so ligar). O resto e uma base diferente (`queue2`, `native/kelvaroq-render`, UMA, DXR, wave64 proprio)
  e nao se aplica por patch; nao foi lido linha a linha (tamanho total ~1,2 MB de diff). Candidatos futuros: 0019 `PAGE_MAPPING_RUNS`,
  0023 `RECYCLE_COMPARE_SLOTS`, 0025/0034 `SCATTER_RUNS`, 0012 `STAGING_POOL`, 0015 `TEXTURE_STAGE_*`, 0029 `HEAP_SYNC_TABLES`.

## Verificacao honesta

- `cargo check --locked --features diagnostics -p victory` passou. Testes unitarios NAO foram rodados (os do `port_journal.rs`, `behind.rs`,
  `frame.rs` vieram junto com os arquivos).
- Nenhuma opcao foi testada com o jogo. Ligar uma por vez e comparar `ms/frame` e "waiting for the heaps' records" no `logs\ultimo.log`.
- Se o `descriptor_sites::apply` imprimir `0 of 6` patched, o exe do jogo nao e o esperado: o PORT_2 fica sem efeito (cai no caminho antigo).
