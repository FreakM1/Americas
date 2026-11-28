# Belobug (VIctory-Belobug-AMD): lista COMPLETA de patches/portas, estado no freakshow e prioridade

Analise SOMENTE LEITURA (nada compilado nem executado; o clone e fonte nao confiavel).
Clone: `VIctory-Belobug-AMD\` (tem UM so commit, `4eb6cfd`, merge do PR #324; nao ha historico nem pasta de patches:
os patches sao chaves `VICTORY_*` + arquivos `port_*.rs`). Metodo: lista de todas as chaves `VICTORY_*` lida em
`crates\`, `apps\`, `scripts\` das duas arvores (405 no Belobug, 391 no freakshow), `diff` arquivo a arquivo de
`crates\`, leitura dos comentarios de cada chave. "B:" = `VIctory-Belobug-AMD\crates\...`, "N:" = `freakshow\crates\...`.
Complementa `docs-belobug-achados.md` (que ja cobria 15 itens; aqui o estado foi REVERIFICADO: varios daqueles itens
ja foram portados no freakshow desde entao).

Legenda de ganho: numeros "do autor" sao da AMD RX 7900 XTX + i9-12900K (24 threads); NAO medidos aqui.
Hipoteses minhas vem marcadas "(hipotese)".

---

## 0. Resumo de 10 linhas

- Portado e so falta MEDIR/ligar: PORT_1, PORT_5 (CBV), SPANS_QUICK, SYNC_IN_PLACE, RETIRED_SHARDS, UNDER_FUSED,
  QUEUED_BITMAP, Made 16384 travas, TEXTURE_LOOK_MS, AMBIENT_SETTLE, POOL_SMALL, SYNC_FINE, SHOW_AFTER, FILL_TITLE=1,
  FRONT_PLAN (metade barata do PORT_6 vinda do fork sley).
- NAO portado e vale a pena para a RTX 5060 Ti / i5-9400F: **PORT_2 DESCRIPTORS** (maior ganho de CPU), PORT_7 parte 1,
  SHOW_NEW_LATER (estabilidade), PLACED_READERS, depois PORT_6 completo.
- NAO portado, serve so para OUTRO PC: FRAME_INTERVAL_MS/TITLE_FPS (acima de 30 fps), CACHE_CORES/LANE_CORE (CPU
  8+ nucleos / X3D), COMPILER_GUARD+WARM_BAD (driver AMD RDNA4), FSR/FidelityFX (`external.rs`, `fidelityfx.rs`),
  D3D12_ADAPTER (notebook/iGPU+dGPU), VICTORY_OUTPUT (4K nativo).
- Nao portar: TEXTURE_STORE (pior), GUARD_HOT (pior), UP_QUEUE, JOIN_BARRIERS, ASK_NORESET/ASK_SPREAD (sem ganho comprovado).
- PORT_3 e PORT_4 NAO existem como codigo no clone (so aparecem "port #1, 2, 5, 6, 7"; a "patch #4 part 1" citada em
  `port_journal.rs` e a parte 1 do PORT_7).

---

## 1. Tabela mestre

Colunas: Gargalo = CPU (thread que submete / threads de apoio), GPU, IMG (imagem/estabilidade), RAM/VRAM.
Estado no nosso = "tem" (codigo presente), "desligado" (presente mas default 0 no .cmd/launcher), "NAO".

| # | Patch / chave (Belobug) | O que faz | Gargalo | Ajuda em | Estado no freakshow | Risco | Prioridade p/ 5060 Ti + i5-9400F |
|---|---|---|---|---|---|---|---|
| 1 | PORT_1 `VICTORY_PORT_CONSTANTS=1` (`port.rs`) | Heap grafico de 32 bits do jogo (174 MB de constantes) mapeado de novo e aberto como heap de host; a GPU le onde o jogo escreve (sem upload/fill) | CPU (17 MB/quadro subindo, ~6000 fills) | AMD com PCIe largo/ReBAR; CPU fraca ate ganha. GPU pode PIORAR se o barramento for estreito | tem (`port.rs`), `PATCH_CONSTANTES=0` (piorou a GPU) | medio | **Deixar 0 na 5060 Ti**; testar so em outro PC (ver sec. 4) |
| 2 | PORT_2 `VICTORY_PORT_DESCRIPTORS=1` (+`_CHECK=16`, `_EVERY=8`) | Patcha 6 stores de bytes do exe (`vmovups` de registros de descritores) para marcar slots escritos; `sync_heaps` le so os marcados em vez de ~290 paginas/600.000 slots | CPU (thread `victory-heap-sync` 15-16 ms; espera "heaps' records" 5-8 ms) | Todo hardware; mais em CPU fraca (6c/6t saturado). Independe da GPU | **NAO** | ALTO (patch de bytes, stub) | **P1 - maior ganho de CPU** |
| 3 | PORT_5 `VICTORY_PORT_CBV=1` (`port_cbv.rs`, `shader.rs`/`lower.rs`) | Shaders leem constant buffers como bytes crus (raw view/SRV raiz) em vez de copiar ~22.000 CBVs por quadro | CPU (-4,7 ms, autor) | Todos (mas pensado junto com PORT_1: sem ele boa parte ainda e copiada - hipotese) | tem, `PATCH_CBV` (muda chave do cache de shaders) | medio | Ja feito: medir sozinho vs com PORT_1 |
| 4 | PORT_6 `VICTORY_PORT_GUARD=1` (`watch.rs` +1850 linhas) | Lock dos guards de escrita vira RwLock com claim por bloco de 64 KiB; nao pergunta ao kernel sobre memoria de views; planejamento ao lado | CPU (threads do jogo esperando 29 ms -> ~2 ms/quadro; -2 ms) | CPU com muitas threads de jogo; 6c/6t se beneficia (hipotese) | **NAO** | ALTO (deadlock/corrida corrompe memoria) | P3 (so depois de 2, 7) |
| 5 | PORT_6 parte "plan" `VICTORY_PORT_GUARD_PLAN` (default ON no Belobug; `host.rs` 8091-8200, 8484, 8579, 8739) | Planejamento de `refresh_front` dobrado em paralelo quando submissao >= 4096 passos e >= 2 listas | CPU (3-6 ms na thread que submete) | Todos | parcial: `VICTORY_FRONT_PLAN=1` (versao sley, "metade barata"), desligado | baixo-medio | P2: testar FRONT_PLAN=1 primeiro; so portar o resto se sobrar |
| 6 | PORT_7 `VICTORY_PORT_JOURNAL=1` (`port_journal.rs` 224 linhas) parte 1: rodada dos heaps' records pedida no submit do jogo | Espera da lane pelos records ~5 ms -> ~0; -1 a -3 ms | CPU (thread que submete) | Todos; casa com PORT_2 | **NAO** | medio | P2 (depois do PORT_2) |
| 7 | PORT_7 parte 2 (mesma chave): journal do `watch.rs` em 64 shards RwLock | Espera no lock do journal ~3 ms -> ~0,3 | CPU | Todos | **NAO** | ALTO | P3 |
| 8 | `VICTORY_SPANS_QUICK` (`descriptor/host.rs` 225-262, 2713-2742) | Campo `spanned`: slot fora de span nao toma o lock; ~4 ms/quadro | CPU | Todos | tem, desligado (default no Belobug: ON) | baixo | **P0: ligar `OTIM_SPANS=1` e medir** |
| 9 | `VICTORY_SYNC_IN_PLACE` (`descriptor.rs` 600-666) | Le paginas dos records direto, sem copia previa; 12,7 -> 7,4 ms de CPU | CPU | Todos | tem, desligado (Belobug: ON) | baixo | **P0: ligar `OTIM_SYNC=1` e medir** |
| 10 | `VICTORY_RETIRED_SHARDS` (`host.rs` 72-93, 16 partes) | Fila de "retired" em 16 partes, 1 lock cada | CPU (lock) | CPU com varias threads | tem, desligado (Belobug: sempre) | muito baixo | **P0: `OTIM_RETIRED=1`** |
| 11 | `VICTORY_UNDER_FUSED` (`shadow.rs` 2205-2310) | Compara bytes-sob-escrita de shader junto com merge (AVX2) | CPU (4-7 ms) | CPU com AVX2 (todos modernos) | tem, desligado (causou camisa quadriculada; codigo IDENTICO ao do Belobug, causa nossa em outro ponto) | medio (imagem) | P2: reteste depois dos itens 2/6 |
| 12 | QUEUED bitmap (`Queued`, `descriptor/host.rs` 1015-1050; sem chave no Belobug) | Bit por slot "pode estar na fila de texturas": evita lock; ate ~12 ms/quadro de espera somada | CPU (lock) | Todos | tem, `VICTORY_QUEUED_BITMAP=1`, desligado | baixo | **P0: ligar e medir** |
| 13 | `Made` 512 -> 16384 travas (hash multiplicativo) | 2-4 ms somados/quadro | CPU (lock) | Todos | **JA tem** (N: `descriptor/host.rs:142`, sem chave) | muito baixo | feito |
| 14 | `VICTORY_SYNC_FINE=1` (`descriptor.rs` 385-410) | Jobs menores na rodada dos records (2 paginas, 64 por vez) | CPU (1-2 ms de espera) | CPU com varias threads; some se PORT_2 for portado | tem (`descriptor.rs:565`), desligado | muito baixo | P1 barato: ligar e medir |
| 15 | `VICTORY_FILL_TITLE` (=1 e novo =2, `host.rs` 2986-3000) | Fills pequenos de memoria do jogo nao bloqueiam ("title memory read") | CPU (picos de 8-12 ms) | Todos | tem so `=1` (desligado); `=2` NAO | medio (corrupcao silenciosa se errar) | P3 |
| 16 | `VICTORY_PLACED_READERS` (default ON; `host/place.rs` 112-160) | `read_by` so conta leitores DEPOIS da copia colocada | CPU (picos) | Todos | **NAO** | medio | P2 |
| 17 | `VICTORY_SHOW_NEW_LATER` (default ON; `descriptor/host.rs` 346-385, 3350-3390, 2442; `pool.rs` 580-630) | Slot de textura nova so troca quando listas antigas terminaram; evita page fault do 1o byte | IMG/estabilidade (device removed) | Todos; mais com pool/`TEXTURAS` baixo | **NAO** (so o `SHOW_AFTER`, ligado) | medio | P2 (so se ainda houver device removed / manchas) |
| 18 | `VICTORY_POOL_SMALL` (`pool.rs` 108, 660) | Texturas pequenas em 4 KiB (1) ou 64 KiB (0, default Belobug); 4 KiB fez page fault em 256x256 BC | IMG/estabilidade; VRAM (<=60 KiB/textura) | Todos; custo em 8 GB | tem; default NOSSO = ON (inverso do dele) | baixo | P1: testar `VICTORY_POOL_SMALL=0` (nota: options-guide.md diz "manter ON": conflita com o achado dele; medir) |
| 19 | `VICTORY_TEXTURE_LOOK_MS` (`draw.rs` 2350, 4663-4695) | Teto de revisita de slot esperando memoria em ms de relogio, nao em 256 quadros | IMG (manchas cinza/pretas a 7-11 fps) | Todos; muito em FPS baixo | tem (`draw.rs:5292`), desligado; sugerido 1500 | baixo | P1: ligar 1500 |
| 20 | `VICTORY_AMBIENT_SETTLE` (default "250,3"; `ambient.rs`) | Luz ambiente acompanha por relogio, nao por quadro; salto > 3x adotado na hora | IMG (manchas escuras de luz indireta em FPS baixo) | Todos; so afeta o substituto `VICTORY_AMBIENT` | tem, desligado (default Belobug ON) | baixo-medio | P1: ligar "250,3" |
| 21 | `VICTORY_SHOW_AFTER=1` | Slot so mostra textura depois do upload rodar; acabou device loss a cada ~15 min | IMG/estabilidade | Todos | tem, ligado | - | feito |
| 22 | Upload de textura no "prelude" (`texture.rs` `PreludeUpload`, `claim_upload`; `host.rs` `HostList::prelude`) | Upload decidido no submit, apos `refresh()`: zero quadros de atraso (inclui video Bink) | IMG (textura/video 1 quadro atrasado) | Todos | **NAO** (nosso caminho tem BAKE_UPLOAD/flush_for_bake que o Belobug nao tem) | ALTO | P3 |
| 23 | Chave do cache de shaders por `TRANSLATOR_VERSION` (`shader_cache.rs`, `victory-shader/src/lib.rs:29`; `VICTORY_SHADER_FRESH`, `VICTORY_SHADER_KEY=source`) | Editar tradutor deixa de invalidar o cache inteiro | fluxo de trabalho (horas de re-traducao) | Qualquer um que porte PORT_5 etc. | **NAO** | baixo-medio (disciplina de subir a versao) | P2 (antes de mexer em `lower.rs` de novo) |
| 24 | `host/panel.rs` sem `diagnostics` (F3 em build release) | Painel F3 num build sem `--features diagnostics` | CPU (tira ~28.000 chamadas/quadro de cronometro; nosso `LEAN_RECORD=1` ja corta) | CPU fraca | **NAO** | baixo-medio (nosso `menu.rs` depende de diagnostics) | P3 |
| 25 | `VICTORY_LDS_FLAGS` (`lower.rs` 1132; default ON) + tradutor (mask ops, `lane_uniform`, `s_cbranch_execnz`, `image_get_lod`) | Traduz mais programas (regioes LDS so de flags); menos "dropped N without a host pipeline" | IMG (objetos/passes que somem) | Todos, mas linhagem AMD/wave64; `lower.rs` diverge em 991 linhas | **NAO** | ALTO (regressao visual) | P3: pesquisa dirigida, 1 commit por vez + `translate --validate` |
| 26 | `VICTORY_SWEEP_PER_HEAP=1` (cool_fox c64fc9b4; `draw.rs` 605-620, 2041) | Passe de buffers do heap uma vez por view heap, nao um para todos | CPU/RAM | indefinido (off no Belobug) | **NAO** | medio | P4 (sem evidencia) |
| 27 | `VICTORY_FALLBACK_HEAPS=1` (cool_fox 641835a4; `host.rs` 383, `draw.rs` 1558) | Lista sempre com heap de view/sampler ligado (heap de 1 slot) quando o jogo nao ligou | estabilidade | indefinido (off no Belobug) | **NAO** | baixo | P4 |
| 28 | `VICTORY_XMA_REFILL=1` (cool_fox fabb872a; `victory-hle audio.rs` 521-570) | Decoder XMA publica so blocos inteiros; max 8 passos vazios (voz em loop quebrada nao trava) | audio | Todos | nosso `audio.rs` ja tem o corpo SEM chave (sempre ligado) | - | feito (equivalente) |
| 29 | `VICTORY_RESIDENCY=1` / `_LIMITED` (cool_fox; `residency.rs`) | Orcamentos de RAM/commit para prefetch de textura | RAM | PC com pouca RAM (<=32 GB) | **JA tem**, sem chave (sempre ligado; `LIMITED` automatico <=32 GB) | - | feito. Nota (hipotese): num PC de 64 GB os orcamentos "de PC pequeno" nao se aplicam, ok |
| 30 | `VICTORY_PLANES` (default ON; `compose.rs`) | Compoe 2o plano apresentado (HUD) sobre o 1o (Series S) | IMG | Todos no perfil Series S | **JA tem** (sem chave) | - | feito |
| 31 | `VICTORY_DSTORAGE_STAGING_MB` (`dstorage.rs` 232) | Piso do buffer de staging do DirectStorage | CPU/IO | CPU fraca | **JA tem** (N: `dstorage.rs:236`) | - | feito |
| 32 | `merge_under_writes` agrupado (`shadow.rs`) | Chama `card_changed_runs` 1x por faixa e `dirty.reserve` | CPU | Todos | NAO (ganho pequeno) | baixo | P4 |
| 33 | `VICTORY_METER_THREAD` (default ON; `host.rs` 9230) | Linhas de estatistica em thread propria; tira ~30 ms a cada 5 s do que apresenta | CPU | Todos | NAO | baixo | P4 |
| 34 | `VICTORY_UNWIND_CHECKS` (default ON; `victory-loader crash.rs` 652-673) | Pilha de crash validada antes de ler (nao crasha de novo ao reportar crash) | robustez | Todos | **NAO** | muito baixo | P3 |
| 35 | `victory-gpu/src/pipeline/known/writer.rs` + `known.rs` `warm-bad.txt`, `VICTORY_COMPILER_GUARD`, `VICTORY_WARM_BAD` | Thread unica grava o livro de pipelines; pega crash do compilador do driver AMD (29 pipelines compute no RDNA4) e lista os ruins | estabilidade (crash do driver) | **SO AMD** (RDNA4 principalmente) | NAO | medio | Outro PC AMD |
| 36 | `VICTORY_FRAME_INTERVAL_MS` + `VICTORY_TITLE_FPS` (`victory-loader frame_rate.rs` 336 linhas; `apps\victory run.rs` 205-228; `victory-gpu frame.rs`) | Patcha 2+ leituras do ajuste de FPS do exe (byte-checado) e muda o relogio de quadro: menus/videos a 60, jogo acima de 30 | ritmo de quadro | **Qualquer PC que passe de 30 fps** (nao o seu: 7-11 fps) | NAO | medio (patch de bytes) | Outro PC forte |
| 37 | `VICTORY_OUTPUT=WxH`, `VICTORY_FFX_SCALE`, `VICTORY_UPSCALER` (`victory-loader resolution.rs` 430 linhas) | Tamanho de saida do jogo (1280x720 .. 3840x2160, Series X) e escala via FidelityFX; Belobug mediu -16 ms de GPU com `OUTPUT=1920x1080` | GPU | PC forte no perfil Series X; FFX_SCALE e inseguro (crash a 0.5) | NAO (temos `RENDER_SCALE` + `OWN_UPSCALER` em `hooks.rs`) | medio (bytes) | Outro PC (Series X) |
| 38 | FSR/FidelityFX PC: `external.rs` (71 linhas), `victory-hle fidelityfx.rs` (897) + teste, `VICTORY_FSR_4K`, `VICTORY_FIDELITYFX_DIR`, `VICTORY_FSR_TEST_PRESET` | Upscale FSR 4.1.2 (RDNA4) ou 3.1 (resto) via DLL assinada `amd_fidelityfx_upscaler_dx12.dll` | GPU | FSR4 so RDNA4; FSR3.1 roda em NVIDIA/Intel tambem (hipotese: depende da DLL AMD que voce precisa fornecer) | NAO | medio-alto (897 linhas) | Outro PC / opcional |
| 39 | `VICTORY_CACHE_CORES` (default ON), `VICTORY_LANE_CORE=1` (`cores.rs`) | Threads nos nucleos do maior cache (X3D); thread de submit com nucleo so dela | CPU (afinidade) | **Ryzen X3D; CPUs 8+ nucleos/HT**. `LANE_CORE` PIORA 6c/6t (reserva 1 de 6 nucleos) | NAO | baixo | Outro PC (X3D / 12900K etc.) |
| 40 | `VICTORY_D3D12_ADAPTER` (`victory-shader emit/host.rs` 104-135; runtime+pipelines prefere alto desempenho SM6.6) | Escolhe a GPU por indice/nome | selecao de GPU | **Notebook / iGPU+dGPU / duas GPUs** | NAO | muito baixo | Outro PC |
| 41 | `VICTORY_KBM_GTA=1`, `VICTORY_MOUSE_SENS`, `_INVERT_Y` | Mapa teclado/mouse tipo GTA V | controle | - | NAO (temos mouse proprio, `input.ini`, F2) | - | descartar |
| 42 | `VICTORY_TEXTURE_STORE` (`texstore.rs` 294) | Texturas convertidas guardadas entre execucoes | CPU/IO | - | NAO | - | **NAO portar**: autor mediu ~8 ms/quadro A MAIS |
| 43 | `VICTORY_GUARD_HOT=<ms>` (`watch.rs` 1490, 2357) | Bloco "quente" descansa mais | CPU | - | NAO | - | **NAO portar**: mediu PIOR (45,6 -> 47,8 ms) |
| 44 | `VICTORY_UP_QUEUE=1` (`host/upq.rs`) | Fila de copia propria para upload (off, sem ganho provado) | CPU/GPU | - | NAO | - | NAO portar |
| 45 | `VICTORY_JOIN_BARRIERS=1` (`host/rec.rs`) | Junta barriers (2,4 de 79,5 ms em replay) mas poe Mutex em todo `Deref` | CPU | - | NAO | - | NAO portar |
| 46 | `VICTORY_ASK_NORESET`, `VICTORY_ASK_SPREAD` (`watch.rs` 628-668) | Variantes de como perguntar ao write watch (off) | CPU | - | NAO | - | NAO portar |
| 47 | `VICTORY_INDIRECT_REST` | Fork liga por padrao o que nos deixamos desligado de proposito | IMG | - | tem (0) | - | NAO copiar o default |
| 48 | Diagnosticos: `VICTORY_LIGHT_PROBE(_LUX)` (`lightprobe.rs`), `texlate.rs`, `host/traffic.rs`, `host/stamps.rs`, `host/upcheck.rs`, `host/torn.rs` (parte de `FETCH_CHECK`, ja tem), `host/indirects.rs`, `VICTORY_MEMORY_CATEGORIES`, `VICTORY_TIMER_LOG`, `VICTORY_WAVE_DUMP`, `VICTORY_WINDOW_BUDGET_MB`, `VICTORY_DISPLAY_PROFILE_TEST_IMAGE`, `VICTORY_CARD_SPANS` | Medicao/depuracao | - | - | alguns (`torn.rs`, `indirects.rs` verificar) | - | P4 so se precisar medir |

Itens 1-3, 21 e outros "tem" ja foram portados e documentados na skill `victory-port`.

---

## 2. Receitas exatas de porte (so o que NAO esta no freakshow)

### 2.1 PORT_2 DESCRIPTORS (P1)
- Copiar de B: `victory-gpu\src\port_descriptors.rs` (735 linhas) e `victory-loader\src\descriptor_sites.rs` (318).
- Registrar: `pub mod port_descriptors;` em N `victory-gpu\src\lib.rs`; `pub mod descriptor_sites;` em N `victory-loader\src\lib.rs`;
  `pub use victory_gpu::port_descriptors;` em `victory-hle\src\lib.rs`.
- Ganchos (linhas de B):
  - `descriptor.rs:153` `port_descriptors::mark(handle)` dentro de `mirror`.
  - `descriptor.rs:1753` `adopt(start, desc.count)` ao criar heap de views placed+visible.
  - `descriptor.rs:426-443, 541-543, 581` em `sync_heaps` (`adopted/take/ask_due/asked/to_check/plan_parts/was_taken_in_check/missed`).
  - `descriptor.rs:750` `port_descriptors::line(frames)`; `descriptor.rs:909` `let_go(self.start)`.
  - `watch.rs:3833` `port_descriptors::faulted(at, r.ExceptionAddress)` no handler de falha.
  - `victory-hle\src\host.rs:87` `port_descriptors::import(name, ours)` (troca `memcpy/memmove` do jogo por versoes que marcam).
  - `apps\victory\src\run.rs:196-205` `descriptor_sites::apply(...)` + `hooked(...)` (depois de `write_sites::apply_asked`).
- Chaves: `VICTORY_PORT_DESCRIPTORS=1`, `VICTORY_PORT_DESCRIPTORS_CHECK=16`, `VICTORY_PORT_DESCRIPTORS_EVERY=8` (rede de seguranca:
  paginas inteiras lidas a cada 8 quadros; slots que ninguem marcou sao refeitos e contados).
- Verificado (no `docs-belobug-achados.md`, leitura binaria sem executar): os 6 sites (`image+0x4d9f04f, 0x4d9f10d, 0x4d9f19c,
  0x4eec95d, 0x4eeca08, 0x4eeca82`) tem os bytes esperados no exe 1.0.2.1; o codigo recusa (`Hooked::Differs`) site que nao bata.
- Nosso `descriptor.rs` ja difere (Priority etc.): ganchos A MAO, nao patch inteiro. Nao depende do PORT_1.
- Medir: log "waiting for the heaps' records" (mediana nossa 7,9 ms) e a thread `victory-heap-sync` (15-16 ms).
- Reverter: `VICTORY_PORT_DESCRIPTORS=0`. Sintoma de falha: log `a view record that no store told of` subindo; imagem quebrada; device removed.

### 2.2 PORT_7 parte 1 (P2)
- Copiar `port_journal.rs` (224). Ganchos: `descriptor.rs:273-319` (`begin_sync_heaps_after`, `round_after_now`, `round_mark`),
  `host.rs:3864` (line), `5756-5757` e `5947` (`needed`, `heaps_waited`), `7648/7678/7712` (`prep_wrote()`),
  `queue\behind.rs:514-535, 680` (`Work::mark_now/mark_later/raises/marked`, `State::floors`, `set_mark`).
- A chave do Belobug liga as DUAS partes (`watch::port_journal()`): para so a parte 1, fazer `port_journal::on()` ler chave propria
  (ex. `VICTORY_PORT_JOURNAL_HEAPS=1`). Portar junto ou logo depois do PORT_2.

### 2.3 SHOW_NEW_LATER (P2, estabilidade)
- B: `descriptor/host.rs` `show_new_later()` 355, `NEW_PENDING` 365, `NEW_LATER` 369, `begun_before(view)` 374, uso 3353-3390, 2442 (`FLIPS`);
  `pool.rs` `UNSEEN` 599, `NEWEST_BEGUN` 601, `any_unseen()` 605, `begun_before(texture)` 616, `made_now`. Chave `VICTORY_SHOW_NEW_LATER=0` desliga.
- Cuidado: interage com nosso `neutral()`/bake e `keep_shown`; testar com `SHOW_AFTER=1` (ja ligado). So se ainda houver device removed.

### 2.4 PLACED_READERS e FILL_TITLE=2 (P2/P3)
- `host/place.rs` `read_by(runs, written)` (B 112-160): so leitores DEPOIS da copia colocada; `host.rs` chamador ~3150-3175 passa `written`.
  Chave `VICTORY_PLACED_READERS=0` volta ao antigo. `fill_is_titles` modo 2 (B host.rs 2986-3000).

### 2.5 Cache de shaders por TRANSLATOR_VERSION (P2)
- B: `victory-shader\src\lib.rs:29` `pub const TRANSLATOR_VERSION: u32 = 2;` (+ comentario "suba a cada mudanca de traducao"),
  `shader_cache.rs` linhas 15-57 (`VICTORY_SHADER_FRESH=1`, `VICTORY_SHADER_KEY=source` volta ao antigo), `shader_cache.rs:117` lista de chaves que entram na hash (inclui `VICTORY_LDS_FLAGS`).
- Evita re-traduzir tudo ao editar `lower.rs` (PORT_5/NAN_SCRUB/etc.). Disciplina: subir a versao a cada mudanca de saida.

### 2.6 PORT_6 completo (P3, ALTO risco)
- B `watch.rs` (+1850 linhas): `GUARDS: RwLock<Guards>`, claims por bloco de 64 KiB (`BUSY`, `Claims`), `guard_shared`, `protect_claimed`,
  `open_given`, `VIEWS`/`known_views`/`refused_as_view`, `Blocks(Bits)`; `host.rs` ~8091-8200 (`list_front`, `join_fronts`, `refresh_spans`), gate 8484.
  Chave `VICTORY_PORT_GUARD=1`. Ordem de claims crescente e obrigatoria. So com teste.

### 2.7 Prelude upload (P3, ALTO risco)
- B `texture.rs` (`PreludeUpload`, `claim_upload` swap atomico de `uploaded`/`dirty`, `finish_refresh`), `host.rs` (`HostList::prelude`, `run_deferred` devolve `Vec<(PreludeUpload,bool)>`, `Step::Texture`). Conflita com BAKE_UPLOAD/`flush_for_bake`/`ahead::drain`.

### 2.8 FRAME_INTERVAL_MS (so outro PC)
- Copiar `victory-loader\src\frame_rate.rs` (336) + registrar em `victory-loader\src\lib.rs`; bloco de `apps\victory\src\run.rs:205-228`;
  `victory-gpu\src\frame.rs` (relogio de quadro; `VICTORY_FRAME_INTERVAL_MS`, `VICTORY_TIMER_LOG`). Usa os mesmos stubs de bytes (checados, `Patched::Done/Differs`).
- Uso: `VICTORY_FRAME_INTERVAL_MS=16.667` (60), `8.333` (120), `0` sem limite; `VICTORY_TITLE_FPS=<n>|off`.

### 2.9 Outros (so quando precisar)
- `cores.rs` (B) vs N: copiar funcoes `cache_cores()`/`lane_core()` e a parte que escolhe conjuntos de CPU; chaves `VICTORY_CACHE_CORES`, `VICTORY_LANE_CORE`.
- `D3D12_ADAPTER`: B `victory-shader\src\emit\host.rs:104-135` (+ a escolha de adaptador no runtime `victory-gpu\src\device.rs`/`dxgi.rs`; comparar com N).
- COMPILER_GUARD/WARM_BAD: B `pipeline\make.rs:105-225`, `pipeline\known.rs:262`, `pipeline\known\writer.rs`; `warm-bad.txt` na pasta do livro.
- FSR/FFX: `external.rs`, `victory-hle\src\modules\fidelityfx.rs` (+`modules\mod.rs:20,78`), `tests\fidelityfx.rs`; precisa da DLL AMD assinada (nao distribuida aqui; `VICTORY_FIDELITYFX_DIR`).

---

## 3. Ordem de execucao recomendada (um escritor so, uma porta por vez)

0. Sem codigo novo, so ligar e medir (cada um com chave no .cmd/launcher): `OTIM_SPANS=1`, `OTIM_SYNC=1`, `OTIM_RETIRED=1`,
   `VICTORY_QUEUED_BITMAP=1`, `VICTORY_SYNC_FINE=1`, `VICTORY_FRONT_PLAN=1`, `VICTORY_TEXTURE_LOOK_MS=1500`, `VICTORY_AMBIENT_SETTLE=250,3`,
   teste de `VICTORY_POOL_SMALL=0`. Comparar mediana de "lists' steps" (35 ms), "waiting for the heaps' records" (7,9 ms) e FPS no mesmo trecho.
1. PORT_2 (sec. 2.1). 2. Cache de shaders por versao (2.5), se for mexer no tradutor. 3. PORT_7 parte 1 (2.2). 4. PLACED_READERS (2.4).
5. SHOW_NEW_LATER (2.3) se ainda houver device removed/manchas. 6. PORT_6 completo e prelude upload so com problema concreto no log.
7. Itens "outro PC" (secao 4) quando for usar aquele PC.

---

## 4. Notas por hardware

### RTX 5060 Ti 8 GB + i5-9400F (6c/6t, sem HT), 32 GB, B360 (seu PC atual)
- Servem: itens 0 (ligar), PORT_2, PORT_7 p1, PLACED_READERS, SHOW_NEW_LATER, TEXTURE_LOOK_MS, AMBIENT_SETTLE, cache por versao.
- NAO servem aqui (mas guarde para outro PC): FRAME_INTERVAL_MS/TITLE_FPS (voce esta em 7-11 fps), CACHE_CORES (nao e X3D),
  LANE_CORE (reserva 1 de 6 nucleos: piora), COMPILER_GUARD/WARM_BAD (driver AMD), FSR/FFX, D3D12_ADAPTER (so se tiver iGPU ligada), `VICTORY_OUTPUT` 4K.
- PORT_1: piorou a GPU. Hipotese (nao medida): a 5060 Ti negocia PCIe x8 e a B360 e PCIe 3.0, entao ~8 GB/s para a GPU ler constantes da RAM do PC;
  numa placa PCIe 4/5 ou com ReBAR/SAM o resultado pode ser outro. Como PORT_5 foi desenhado para ler "no lugar" junto com PORT_1, medir o CBV SOZINHO vs com PORT_1.
- 8 GB de VRAM: `POOL_SMALL=0` custa ate 60 KiB por textura pequena (vigiar `lack of room`); `RESIDENCY` ja ativo (limite <=32 GB).
- 6c/6t: `LANE_CORE` e `VICTORY_*_THREADS` altos (padroes pensados para 8+ nucleos) atrapalham; PORT_6/PORT_2 (menos CPU somada) tendem a valer mais que no autor (hipotese).

### Outro PC com AMD (RX 7000/9000)
- Origem dos patches: todos medidos aqui. Ligar PORT_1+2+5+6+7 (README: 57-75 ms -> ~45 ms no 7900 XTX). `COMPILER_GUARD`/`warm-bad.txt` evita crash do compilador
  no RDNA4 (29 pipelines compute). FSR 4.1.2 so RDNA4 (cai para FSR 3.1). Filtro de sonda "magenta" (`ambient.rs`) so AMD. `VICTORY_CACHE_CORES` para X3D.
- `FRAME_INTERVAL_MS=16.667` se passar de 30 fps.

### Outro PC com NVIDIA (RTX 3000/4000/5000)
- RTX 3090 (24 GB) foi testada por um colaborador (issue #333): renderizou, 530-545 ms/quadro (build antigo cd8dfc0): nada garantido.
- Mantem: NAN_SCRUB, BVH_MISS, THREAD_TICKET (nossos, NVIDIA 854f57f). PORT_1 depende de largura PCIe: com PCIe 4.0 x16 e ReBAR testar liga/desliga.
- FSR3.1 funciona em NVIDIA em principio (a DLL AMD precisa ser fornecida), mas nao ha DLSS aqui.

### Intel (Arc / iGPU)
- Arc B580 (issue #98): menu abriu, depois 0,7 fps e device removed. Sem suporte confiavel. `D3D12_ADAPTER` ajuda a NAO usar a iGPU por engano em desktop com iGPU.
  `VICTORY_COMPILER_GUARD` pode ser util se o driver Intel tambem crashar no compilador (hipotese).
- CPU Intel hibrida (12900K+): `keep_on_fast_cores` (em `cores.rs`, de fxceless) ja decide threads em P-cores; `LANE_CORE=1` so aqui.

### Pouca VRAM (8 GB ou menos)
- Ligar: `TEXTURE_ROOM_PERCENT=95` + `CARD_ROOM_FOR_TARGETS_MB=1800` (ja no .cmd), `POOL_SMALL=1` (economiza VRAM), `RESIDENCY` (ja). Evitar PORT_1 se a RAM do PC virar "VRAM" via PCIe lento.
- `TEXTURE_MAX` fecha o jogo (device removed): possivel relacao com POOL_SMALL/SHOW_NEW_LATER (hipotese do achados.md); reteste so depois de `SHOW_NEW_LATER`.

### CPU fraca / poucos nucleos
- PORT_2, SPANS_QUICK, SYNC_IN_PLACE, RETIRED, QUEUED_BITMAP, LEAN_RECORD, FRONT_PLAN: tudo que reduz tempo somado de threads. Nao usar LANE_CORE nem aumentar `*_THREADS`.

### CPU forte (8+ nucleos / HT / X3D)
- Defaults do autor (threads altos), `CACHE_CORES` (X3D), `LANE_CORE=1` (opcional), `PORT_6` (lock compartilhado escala com threads).

---

## 5. Observacoes de verificacao / limites

- Nao compilei nem executei nada. Estado "tem/NAO" vem de `grep` das chaves e da leitura dos trechos; antes de portar, reconfirme com `grep -rn <simbolo>` nas duas pastas
  (regra 2 da skill).
- Os defaults do Belobug (SPANS_QUICK, SYNC_IN_PLACE, RETIRED, UNDER_FUSED, SHOW_NEW_LATER, AMBIENT_SETTLE, PLACED_READERS) sao ON la; no freakshow estao OFF/inexistentes.
  UNDER_FUSED: codigo identico; nosso defeito (camisa quadriculada) vem de outro ponto.
- `lower.rs`/`ir.rs` divergem muito (991 linhas de diff so em `lower.rs`; `ticket`/NAN_SCRUB/BVH_MISS so nossos): nao copiar arquivo inteiro.
- Alguns arquivos do freakshow (`menu.rs`, `menu_file.rs`, `hooks.rs`) nao existem no Belobug: sao nossos; nada a portar deles.
