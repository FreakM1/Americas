# VIctory-NVIDIA "novo" (trustno1-coder, main @ 63b902f): o que mudou, o que serve ao freakshow

Estudo SO DE LEITURA. Nada do repositorio externo foi executado, compilado ou instalado (so `git clone`, `git log/show`, `diff`, `grep`).
Nenhum codigo do freakshow foi editado. Todo numero de ganho abaixo e do AUTOR (outro hardware) e **NAO foi medido por nos**.
Clone: `..\VIctory-NVIDIA-novo` (HEAD `63b902f` "Series S picture row in F1 down to 540p, memory stack on by default", 1480 commits, 23/11 a 28/11/2026).
Copia antiga: `..\VIctory-NVIDIA-pepezin` (fork pepezin-ai, branch `fg-constants-fix`, 1 commit `1469efe` de 27/11 00:10 -03, 271 arquivos).
Os hashes citados existem no clone novo: `git -C ..\VIctory-NVIDIA-novo show <hash>` mostra a mudanca exata.

## 1. O que mudou desde a copia antiga

### 1.1 A natureza da mudanca (importante)
- **Nao e uma continuacao linear.** O commit antigo `1469efe` NAO existe no historico novo (`git cat-file` falha). A copia antiga e um
  instantaneo de uma linha (pepezin-ai) baseada no "cool_fox/pareto" + DLSS-FG proprio (`fg.rs`, `dlss.rs`, `ffx.rs`, `stretch.rs`, `hooks.rs`, `halves.rs`).
  O novo e `trustno1-coder/VIctory-NVIDIA` main, que em 26/11 19:41 (`4db4277`) **trocou de base para o "foxhound"** (readmet3xt-lab/foxhound;
  "its tree is kept in history, not in the files") e depois recebeu o trabalho do fork por cima (menu F1, DLSS/Streamline, launcher) e dezenas de PRs de terceiros.
- Diferenca de arvore: 117 arquivos diferem, 18 existem so na antiga, 36 so na nova; ~40 mil linhas de diff (sem Cargo.lock). Chaves `VICTORY_*` no codigo: 386 (antiga) -> 482 (nova); 131 novas, 35 sumiram.
- **O que a antiga tinha e a nova NAO tem** (e o freakshow USA): `VICTORY_RENDER_SCALE`, `VICTORY_OWN_UPSCALER`, `VICTORY_NAN_SCRUB`, `VICTORY_BVH_MISS`,
  `VICTORY_PIPELINE_WAIT_ONCE`, `VICTORY_RELAY_CROSS`, `VICTORY_TEXBACK_ASYNC`, `VICTORY_FG_*`, `VICTORY_GAMEPAD_MOUSE`. Portanto **nao trocar o freakshow pelo novo**: perderia a escala interna propria (ESCALA=0.667), o NAN_SCRUB etc.
  Na nova a escala interna so existe atrelada a DLSS (`VICTORY_DLSS_MODE`) ou a `NATIVE_1440P`/`RENDER_1080P` (patch de bytes do exe).
- O freakshow descende da mesma familia (cool_fox/Belobug); por isso muitos arquivos sao quase identicos e os patches abaixo caem em funcoes que existem nos dois lados
  (confirmado: `Shadow::gpu_writes` em `shadow.rs:3310` do freakshow = `3449` do novo; `queue_texture` `descriptor/host.rs:2768` = `3305`; `dstorage.rs:631-637` = `632-668`).
  Ja existem no freakshow e no novo (equivalentes): THIN, JOIN_PARTS, RELAY*, WIDE_BACK, SYNC_IN_PLACE, SPANS_QUICK, SYNC_FINE, HELPER_PRIORITY, UPLOAD_AHEAD, PORT_CONSTANTS (PORT_1), e o equivalente de HEAP_SYNC_AT_SUBMIT (= nosso `VICTORY_PORT_JOURNAL_HEAPS`, ver `host.rs:5639` `begin_sync_heaps_after`).

### 1.2 Commits, por grupo (so os reais; autores variados; muitos "Claude Opus 5.5" como co-autor)
**CPU / submissao (foxhound "agent/*", 26-27/11):**
`717687b`/`50c15a1` WC_NO_BACK + WC_BAR; `2f81d0c` WC_NO_BACK_MIN_KB; `fb838e8`/`a83bc91` SOFT_VIEWS; `9cb55c7` MAP_RUNS (copias de mapeamento por run);
`72a546b` LAZY_VIEWS (2 fps, nao usar); `3f55056` FAULT_UNLOCKED; `71fb272` GUARD_HOT; `2393ebb` merge guards; `28f6e25` INDIRECT_MERGE;
`fa88dc7` ASYNC_QUEUE=plan (so planeja, nao cria a fila); `2ad55e6` QUEUE_MARKS; `abf1020` QUEUE_BATCH; `5dda41d` QUEUE_HOST_TEXTURES; `8625c3a` TABLED_REREAD; `2ff3e4a` merge texqueue;
`ee3fb52` SHOW_NEW_LATER, `91df493` PRELUDE_UPLOADS (portes do Belobug); `f1edd66` merge "submit": `ed252ec` (divisao do tempo da thread de submissao em release),
`a7b8667` FRESH_OPEN, `19720fe` Batch por thread, `8c1fa5d` acordar so as threads necessarias, `66f7e54` HEAP_SYNC_FIRST, `769fe52` SYNC_IN_PLACE, `96dfd9b` SPANS_QUICK/SYNC_FINE, `d2e24b3` HEAP_SYNC_AT_SUBMIT;
`c0f627e`/`89cfae2` (meetings de ondas no tradutor, GPU); `80c70b7` HELPER_PRIORITY (Indy2l); `5b36758` estatistica filler-twins so em diagnostics; `9fed897` "frame meter" com mediana/p95/p99.
**Texturas/memoria:** `64d4931` (water light ligada, PLACED_FOLD off, TEXSPK_PASS_MS=8, PASSES_HOT, memory stack skornuta: SLOT_EVICT/ALLOCATOR_TRIM/BUDGET_PACK), `63b902f` (memory stack ligado por padrao),
`30b979e`/`c5f7528` (sem "arena storm" quando a faixa baixa enche), `ecfa1a6` POOL_STATS, descriptor: placed views (`144aca0`, `89fd936`, `4eead67`).
**Imagem:** AMBIENT_SPECULAR (`2db59d4`,`ff18de2`), EARLY_DEPTH (`41b4a05`), WATER_LIGHT (`64d4931`), FILTER_3D, LEAVE_OUT (heat-haze + defrag de decals), NATIVE_1440P.
**DLSS / frame gen / launcher (NAO interessam ao usuario; guardar para outro PC):** `fc8b9ca`, `89dca0a`, `175d62f` (Streamline), `29d8dbf` (FSR3 FG), `0cef07e` (MFG Unlocker), `22c6be2`/`c1cbdc9` (menu F1, save share), `Play-VIctory.cmd`, `PLAY_FRAMEGEN.cmd`, `scripts/*.ps1`, `Get-*.cmd`, DualSense/PS4 (`025abd3`).
**Correcoes/estabilidade de terceiros (27/11):** BCPack BC7, formatos 189-191, HLE xmem/xgamesave/kernel, `1d3b414` slots de tabela, `2cffd2d` fence timestamp, `d8b258a` view/min level, `5b6955c` BC multisample, `78e99b9` compare paralelo, `f37703e` D3D12 startup, `3f054e4` present na janela do titulo, etc.
**Docs com medicoes (27-28/11):** `docs/findings.md` (RX 7900 XTX; RTX 5070 Ti Laptop; RTX 5080), `docs/windows-memory.md` (8 GB), `docs/dlss.md`, `docs/replay.md`.

## 2. Itens relevantes, um a um
Legenda "temos?": SIM/PARCIAL/NAO (grep de chaves `VICTORY_*` e arquivos no freakshow). "HW": i5-9400F 6c/6t + RTX 5060 Ti 8 GB = **SERVE**; **OUTRO PC** = so vale em outra maquina.
Dado local que motiva a ordem (`logs\anterior.log`, 27/11 18:19, cena pesada): 9-11 fps, 94-114 ms/quadro = **65-92 ms "preparing"** (copies 28-58 ms / 46-49 MB; textures 2-4 ms) + **25-32 ms "copying back"**; GPU 0-1 ms; "asking write watch" 260 pedidos/6,2 ms e **8,7 ms esperando guardas + 4,3 ms trocando protecoes**, 335 blocos tornados read-only por quadro.

### N1. Ajustes so de variavel (ZERO codigo) que o launcher do autor usa e o `Play-Freak.cmd` nao
- O que e: `scripts/play-foxhound.ps1:74-104` / `apps/victory/src/play.rs:57-115` listam a configuracao "recomendada" do autor. As chaves ja existem no codigo do freakshow, so os padroes diferem.
- Temos? PARCIAL. Freakshow padrao no codigo: `TEXTURE_STAGE_MS=250` (`draw.rs:2857`), `TEXTURE_CATCHUP` ligado (`draw.rs:2863`), `RIPE_BLOCKS=12` (`pool.rs:101`), `POOL_SMALL` ligado (`pool.rs:505`), `HELPER_PRIORITY` desligado (`cores.rs:287`), `SYNC_FINE` desligado (`descriptor.rs:676`), `TEXTURE_NO_WAIT=0` (Play-Freak.cmd:196), `CARD_BUFFERS_MIN_KB=1024` (autor: 64). Autor: `TEXTURE_STAGE_MS=16, TEXTURE_CATCHUP=0, RIPE_BLOCKS=0, POOL_SMALL=0, TEXTURE_NO_WAIT=1, SYNC_FINE=1, HELPER_PRIORITY=1, CARD_BUFFERS_MIN_KB=64, LEVELS_ON_DEMAND=0`.
- Ataca: tempo da passada de texturas por indice na thread quente; custo de pool/ripe; lock de spans.
- HW: SERVE (testar uma por rodada). Risco: `STAGE_MS=16`/`CATCHUP=0` fazem textura aparecer mais tarde (pop-in), nao corrompem; `TEXTURE_NO_WAIT=1` ja foi desligado de proposito por nos; `HELPER_PRIORITY=1` em 6c/6t pode piorar (ver N12); `CARD_BUFFERS_MIN_KB=64` poe mais buffers pequenos na VRAM (8 GB: cuidado).
- Receita: no `Play-Freak.cmd`, linhas `if not defined VICTORY_X set "VICTORY_X=..."` (CRLF, ASCII; regra 6 da skill), uma variavel por rodada, comparar `ms/frame`/"preparing" no F3. **Nao e codigo novo.**

### N2. WC_NO_BACK + WC_NO_BACK_MIN_KB=1024  (melhor candidato)
- O que faz: memoria do titulo "write-combined" (protecao 0x400; 2,2 e 3,2 GB) e o que a CPU do titulo escreve e nao le. Sem a opcao, tudo que os shaders escrevem ali e copiado de volta (hash, compare, fetch, merge). Com ela, copias de >= 1 MB deixam o que os shaders escrevem na placa: some o "copying back" dessas faixas. Autor: das compares do quadro, 360 de 730 MB/quadro caem nessa memoria; 36 MB/quadro voltavam.
- Ataca: exatamente nosso "copying back 25-32 ms" e parte do "preparing/copies". A GPU nao e gargalo, entao nao muda imagem por custo, so tira trabalho de CPU.
- Temos? NAO (0 ocorrencias de `WC_NO_BACK`/`is_write_combined`).
- HW: SERVE (CPU-bound). Risco: MEDIO. Sem o minimo (`MIN_KB=0`) as cutscenes ficaram quase pretas na RTX 4070 SUPER (resultados pequenos que o titulo le de volta, p.ex. exposicao, vinham velhos); com 1 MB o autor diz que "fixed frames equal to the plain run". Pagina de 4 KiB escrita pela CPU sobe inteira e leva de volta o que o shader escreveu na mesma pagina; outra copia do mesmo byte nao ve a escrita. Sintoma de falha: cena escura/preta, exposicao errada, flicker.
- Receita (commit `50c15a1` + `2f81d0c`, ~230 linhas, 5 arquivos):
  1. `victory-gpu/src/shadow.rs`: copiar registro de regioes WC (`title_memory_write_combined`, `write_combined_freed`, `is_write_combined`, novo `3330-3365`), `wc_no_back()`, `wc_no_back_min()`, `WC_LEFT` (`2391-2410`), metodo `Shadow::write_combined` (`3473-3485`) e o ramo no inicio de `gpu_writes` (novo `3458-3466`; freakshow `3310`): `if (self.card.is_some() && wc_no_back() && self.len >= wc_no_back_min() || ...) && self.write_combined() { self.written.store(true); WC_LEFT.fetch_add(..); return; }`. **Omitir a parte `WC_BAR`/`mapped` (`wc_bar`, `wc_mapped_for`)**: e experimento (usa VRAM; nao copiar).
  2. `victory-gpu/src/lib.rs`: `pub use shadow::title_memory_write_combined;` (novo `lib.rs:137`).
  3. `victory-hle/src/modules/xmem.rs` (~l.181 do freakshow, apos `title_memory_allocated`): `if !at.is_null() && asked & 0x400 != 0 { victory_gpu::title_memory_write_combined(at as usize, size); }` (novo `xmem.rs:187-190`).
  4. `victory-gpu/src/watch.rs` `title_memory_freed` (freakshow `2476`): primeira linha `crate::shadow::write_combined_freed(at, len);` (novo `watch.rs:2855`).
  5. (opcional) `host.rs` linha de log `WC_LEFT` (novo `9810`).
  Chaves: `VICTORY_WC_NO_BACK=1`, `VICTORY_WC_NO_BACK_MIN_KB=1024`. Padrao desligado. Nao invalida cache de shaders. Testar com `PATCH_*` iguais e comparar frame fixo.

### N3. DSTORAGE: workers abaixo da prioridade normal
- O que faz: `VICTORY_DSTORAGE_PRIORITY` (padrao -1) e `VICTORY_DSTORAGE_WORKERS` (padrao = nucleos). Autor: numa cutscene (timeline tl5) 16 workers rodavam 10 ms/quadro cada e as threads de quadro ficavam "woken, not running yet" 9,5 ms; com prioridade menor os workers pegam so os nucleos que ninguem do quadro quer.
- Ataca: briga por nucleos durante streaming. **Num 6c/6t isso e ainda mais provavel** (nosso docs-alvos-cpu 2.2: threads somadas excedem os 6 nucleos).
- Temos? NAO (`dstorage.rs:631-637` cria `available_parallelism()`=6 workers em prioridade normal, sem `SetThreadPriority`).
- HW: SERVE. Risco: baixo (carregamento de streaming pode ficar um pouco mais lento; sem efeito de imagem).
- Receita (~15 linhas, `commit 64d4931` trecho dstorage): em `victory-hle/src/modules/dstorage.rs` dentro de `STARTED.call_once` (freakshow `631`): ler `VICTORY_DSTORAGE_WORKERS` (n>0) senao `available_parallelism`; ler `VICTORY_DSTORAGE_PRIORITY` (-2..2, padrao -1) e no inicio da closure da thread chamar `SetThreadPriority(GetCurrentThread(), priority)` (`windows_sys::Win32::System::Threading`). Ver novo `dstorage.rs:632-668`. Chave sugerida no .cmd: `VICTORY_DSTORAGE_WORKERS=3`, `VICTORY_DSTORAGE_PRIORITY=-1` (valores nossos: chute, medir).

### N4. TEXSPK_PASS_MS (teto de tempo por quadro da passada de texturas por indice)
- O que faz: limita a soma, por quadro, das execucoes da passada que mexe nas texturas escolhidas por indice (propria + "early"). Os slots restantes esperam o quadro seguinte. Autor: andando no mundo a passada tomava 2,2-2,7 s a cada 5 s nos trechos com quadros > 50 ms (3.000 uploads/s, cada um por staging buffer e detile inteiro).
- Ataca: thread de desenho/submissao (texturas, detile) em streaming.
- Temos? NAO. Equivalente parcial por variavel: `VICTORY_TEXTURE_STAGE_MS` (N1; limite POR execucao, nao por quadro).
- HW: SERVE (CPU) mas custa imagem transitoria: textura "pode aparecer um quadro ou mais depois" em rajadas; permanente nao. Risco: baixo-medio.
- Receita (~40 linhas, `draw.rs`): statics `PASS_FRAME`, `PASS_FRAME_NANOS`; `fn texspk_pass_ms()` e `pass_span_left()` (novo `draw.rs:3195-3230`, `5921-5960`), uso em 2 pontos (`3214` e `3658`). Ver `git show 64d4931 -- crates/victory-gpu/src/draw.rs`. Chave `VICTORY_TEXSPK_PASS_MS=8`. Experimentar primeiro N1 (`STAGE_MS=16`).

### N5. Micro-otimizacoes "comportamento neutro" da ramificacao `agent/submit` (f1edd66)
Todas ligadas por padrao no novo, sem mudar imagem (afirmacao do autor; "built and tested; not yet measured in the game" na mensagem do merge).
| Id | O que faz | Ganho alegado (perfil `y-prof60`, maquina de 16 threads) | Temos? | Arquivos / receita |
|---|---|---|---|---|
| N5a `8c1fa5d` | `shadow::wide` acorda so tantas threads quanto jobs (antes `notify_all`: 4 threads para 2 jobs) | `NtAlertThreadByThreadIdEx` = 2,4% das amostras da thread de submissao; "woken, not running yet" 1,4-6,1 ms da cadeia | NAO | `shadow.rs` `fn wide` (freakshow `1605-1635`; novo `1597-1626`): ~12 linhas, calculo `wake=(jobs.len()-1).min(wide_threads())` e `notify_one` x wake; **trivial, risco ~0** |
| N5b `a7b8667` FRESH_OPEN | lista nova do host fica aberta (nao fecha logo; o reset do titulo pula o `Reset` D3D12) | ~200 closes vazios/quadro = 3% da thread de submissao, ~1 ms/quadro | NAO | `host.rs` (novo `1405-1425`, `6887`) +106, `list.rs` +12; `VICTORY_FRESH_OPEN=0` volta. Risco baixo-medio (ciclo de vida de lista) |
| N5c `19720fe` | `Batch` mantido por thread (nao refeito a cada uma das 28 submissoes/quadro) + um unico `copy_spans` | hash tables = 2,4% da thread + alocacao | NAO | `host.rs` (novo `6145`, `8519-8930`) +114/-32; **host.rs do freakshow divergiu (hooks do port_journal): provavel conflito manual** |
| N5d `66f7e54` HEAP_SYNC_FIRST | rodada dos registros dos heaps comeca quando a submissao pega o lock | espera 2,7-5,8 ms/quadro (corrida 233354) | NAO (temos o equivalente PORT_JOURNAL_HEAPS) | `host.rs` +53; mudanca de TEMPO (nao neutra); `VICTORY_HEAP_SYNC_FIRST=1` |
| N5e `ed252ec` | divisao do tempo da thread de submissao tambem em release | so medicao | PARCIAL (so em diag) | `host.rs` (+72/-79), `queue/behind.rs` +14; util p/ medir no build `play` |
- Bundle realista: N5a + N5b primeiro (pequenos); N5c so se N5a/b nao bastarem. Ganho total esperado: poucos % da thread de submissao (alegacao do proprio autor; em 6c/6t saturado, mover/tirar trabalho so ajuda se **eliminar** trabalho — ver docs-sley-achados.md).

### N6. Fila de texturas sem lock: QUEUE_MARKS + QUEUE_BATCH
- O que faz: o lock unico da fila de texturas por indice (`HostHeap`) era tomado a cada nota que nao muda nada; agora "marcas" atomicas por slot (`QueueMarks`, `descriptor/host.rs:1103`) dispensam o lock, e a passada conta os slots de 16 em 16 (`texture_slots_told`, `texture_slots_due_known`). Neutro em comportamento, ligado por padrao (`VICTORY_QUEUE_MARKS=0` volta).
- Ataca: contencao de lock entre threads de gravacao, heap-sync e passada. Autor: outras threads esperavam 33-44 s de lock em 150 s de execucao; 90.000-250.000 slots/5 s na passada, "telling the queue" 143-400 ms/5 s quase tudo espera de lock.
- Temos? NAO (`QueueMarks`, `texture_slots_told` ausentes). A funcao-base `queue_texture` existe (`descriptor/host.rs:2768`).
- HW: SERVE em parte: a contencao cresce com o numero de threads (maquinas de 16-32 threads); em 6 threads tende a ser menor. Ganho incerto.
- Risco: baixo-medio. Receita: `git show 2ad55e6 abf1020 -- crates/victory-gpu/src/descriptor/host.rs crates/victory-gpu/src/draw.rs` (+199 e +173/+136 linhas; 2 arquivos). Opcionais DESLIGADOS no autor-padrao e que mudam comportamento: `TABLED_REREAD` (`8625c3a`; o launcher do autor liga), `QUEUE_HOST_TEXTURES` (`5dda41d`; autor deixa `=0`). So portar os dois primeiros commits.

### N7. SOFT_VIEWS=copies (views do titulo so nos "livros" ate a CPU do titulo tocar)
- O que faz: cada view do host e um `MapViewOfFile3` (45 us) + `UnmapViewOfFile2` (93-110 us), atras de um lock do kernel que as mudancas de protecao dos guardas tambem usam. Com `copies`, as views das copias de mapeamento de paginas (`CopyPageMappingsBatchX`) nao viram mapeamento ate algo tocar (falha -> materializa). Autor (run `stream2`, 143 s): 445.503 maps (20,1 s) + 349.175 unmaps (32,6 s); 3.294 copias de mapeamento = 33,7 s, uma de 467 ms num quadro de 608 ms. O launcher do autor usa so `copies` ("no cutscene freezes at scene cuts").
- Ataca: tempo de kernel + contencao com os guardas (nosso "8,7 ms esperando guardas, 4,3 ms trocando protecoes" e a mesma familia).
- Temos? NAO. HW: SERVE (CPU/kernel). Risco: ALTO (956 linhas; falha de pagina -> materializa; "Not covered: another call of the host's that the title makes itself with such memory as an argument"; `LAZY_VIEWS` anterior rodou a 2 fps).
- Receita: `git show fb838e8` (`xmem.rs` +616, `watch.rs` +273, `host.rs` +101, `texture.rs` +28, `lib.rs` +6). Portar so `SOFT_COPIES` (flag `which=2`); forca `VICTORY_MAP_THREADS=1` (nos ja usamos). Chave `VICTORY_SOFT_VIEWS=copies`. Fazer SO depois de N2/N3, com backup e interruptor.
- Relacionado, menor: `VICTORY_MAP_RUNS=1` (`9cb55c7`, uma view por run de paginas contiguas; `xmem.rs:1563-1578`; desligado, o autor nao o liga). Prioridade baixa.

### N8. Memory stack (SLOT_EVICT, ALLOCATOR_TRIM, BUDGET_PACK, VRAM_BUDGET_MB)
- O que faz: devolve copias de texturas ociosas sob pressao (SLOT_EVICT_PERCENT 85, MB 256), recria alocadores de lista (cada alocador D3D12 nunca devolve memoria: "1.600 listas seguravam ~2,3 GB"), empacota budgets indiretos de 256 B em slabs de 64 KiB (602 buffers = 37 MB), e `VICTORY_VRAM_BUDGET_MB` limita o orcamento de VRAM.
- Ataca: memoria (RAM/commit e VRAM), nao CPU. Util para **RTX 5060 Ti 8 GB** e sessoes longas (stutter por troca de memoria). Docs: `docs/windows-memory.md` (8 GB: commit do Windows perto do limite; ativar pagefile automatico).
- Temos? NAO. HW: SERVE (VRAM 8 GB) mas nao muda FPS de CPU. Risco: medio (SLOT_EVICT mexe em residencia de textura; no novo vira padrao em `63b902f`). Receita: `git show 64d4931` (resource.rs, host.rs, list.rs).

### N9. FAULT_UNLOCKED e GUARD_HOT (falhas de escrita sem o lock dos guardas)
- O que faz: `3f55056`: 252 de 281 ms das threads do titulo no tratador de falha de escrita, em 14 quadros, eram ESPERA do lock dos guardas (a falha em si leva 8 us na mediana); `FAULT_UNLOCKED=1` abre o bloco sem o lock. `71fb272`: `GUARD_HOT=<ms>` deixa descansar blocos reescritos toda hora (321-1017 blocos read-only e ~330 falhas/quadro no autor).
- Ataca: a MESMA familia do nosso log (335 blocos read-only/quadro; 8,7 ms esperando guardas; 4,3 ms mudando protecao).
- Temos? NAO (`titlewrite.rs` COPY_BESIDE/STORE_BESIDE/WRITE_SITES existem e nao foram testados aqui; ver docs-alvos-cpu 1.2). HW: SERVE, mas **o autor deixou ambos DESLIGADOS** e fora do launcher => sem evidencia de que funcionam. Risco: ALTO (concorrencia; escrita perdida = corrupcao silenciosa). Receita: `git show 3f55056` (`watch.rs` +559) e `71fb272` (`watch.rs` +109). Nao recomendo agora; primeiro testar COPY_BESIDE/STORE_BESIDE (sem codigo).

### N10. INDIRECT_MERGE (junta ExecuteIndirect consecutivos)
- `28f6e25`, +388 linhas em `indirect/merge.rs` + `draw.rs`, `host.rs`, `indirect.rs`, `list.rs`. Desligado no autor; mede "candidatos" no log de release. Alvo: custo de comandos pequenos (~11.000/quadro). Temos? NAO. HW: SERVE em tese, sem numero de ganho. Risco medio. Prioridade baixa: so ler o contador "could join" que ele passa a imprimir antes de decidir.

### N11. Ajustes de imagem que NAO sao FPS (guardar como qualidade)
- `VICTORY_AMBIENT_SPECULAR=1` (estimativa de reflexos sem raios; `ambient.rs`, `Role::Miss`), `VICTORY_EARLY_DEPTH=1` (teste de profundidade antecipado do console), `VICTORY_WATER_LIGHT` (corrige blocos escuros no mar; autor: "30 fps em vez de 25" na primeira volta de barco numa RTX 5070), `VICTORY_FILTER_3D`, `LDS_*`/`LOOPS_WAVE` (tradutor; **invalidam o cache de shaders**), `VICTORY_LEAVE_OUT=02384a60fda6f2d0,731a39171b568298` (tira o defrag de decals, 5,6 ms de GPU, e a passada de heat-haze: **perde efeito de imagem**; GPU nao e nosso gargalo => nao ligar).
- Temos? NAO. Servem a RTX 5060 Ti para qualidade, mas custam GPU/shader e exigem retraducao; nao atacam o gargalo de CPU. Candidato a "depois".

### N12. O que NAO serve a i5-9400F (ou nao ajuda)
- `VICTORY_PASSES_HOT=1`: deixa helpers acordados girando. Autor mede 525->145 ms no pior quadro em 7950X3D, mas avisa: com mais threads ocupadas que nucleos o custo da passada "grew from 28 to 119 us" (`shadow.rs:1560-1595`). **Em 6c/6t saturado tende a piorar.** Nao usar.
- `VICTORY_ASYNC_QUEUE=plan`: so planeja duas filas, nao constroi (nenhum ganho).
- `VICTORY_PORT_CONSTANTS` (PORT_1): o proprio README-foxhound diz "less CPU, but on a 12 GB card the GPU then waits (slower overall)" - coincide com nosso achado (ligado piora).
- `VICTORY_CACHE_CORES`/X3D, `SUBMIT_CORE`: so CPU hibrida/X3D.
- `LAZY_VIEWS=1`: 2 fps no autor.
- `VICTORY_WC_BAR=1`: experimento que gasta VRAM (8 GB: nao).
- `VICTORY_SKIP_BINK`: so pula videos de abertura (carregamento, nao FPS).

### N13. Tudo de DLSS / frame generation / launcher (so OUTRO PC)
`streamline.rs`+`streamline/*.rs`, `fidelityfx.rs`, `external.rs`, `native_1440p.rs`, `play.rs`, `host/menu.rs`+`font.rs` (menu F1), `save_share.rs`, `gameinput/playstation.rs`, `scripts/*`, `Play-VIctory.cmd`, `PLAY_FRAMEGEN.cmd`, `Get-NVIDIA-DLSS.cmd`, `Get-AMD-FSR.cmd`. DLSS-FG 2x em RTX 40, 2-6x em RTX 50; FSR3-FG em AMD/RTX 20-30. O usuario rejeita FG/DLSS: **nao portar**; guardar a pasta clonada para o outro PC. O menu F1 (`host/menu.rs`) e a unica peca que a skill `victory-port` cita como pendencia (ver Pendencias): o `menu.rs` novo e maior e acoplado a Streamline/play.rs.

## 3. Afirmacoes de ganho do autor (NAO medidas por nos)
| Afirmacao | Fonte | HW do autor | Observacao |
|---|---|---|---|
| "Opening rooms mostly 26-30 fps (33-38 ms)"; antes 15-17 fps na mesma sala | `README.md` "Where it stands" | Ryzen 7 9800X3D, 64 GB, RTX 5070 12 GB, Series X 1440p DLSS Quality | CPU de topo com 96 MB L3; nosso 9-11 fps em i5-9400F nao e comparavel |
| "34-37 ms (27-30 fps); our CPU work per frame sets it"; mar aberto ~47 ms, GPU limita | `docs/README-foxhound.md` | Ryzen 7 7800X3D, 32 GB, RTX 4070 SUPER | confirma gargalo = thread de submissao |
| "same rooms ~twice the frame rate" ao trocar para a base foxhound | `README.md` "The base since 2026-11-26" | idem | a troca de base nao e portavel por patch |
| "Memory compares moved to the card: 11 -> ~22 fps" | `README.md` "Speed" | RTX 5070 | nosso freakshow ja tem CARD_* |
| WC_NO_BACK_MIN_KB=1024: gameplay 38,3 -> 33,3 ms; cutscene 47,3 -> 36,3 ms; p95 205 -> 142 ms; thread mais ocupada 57 -> 47% | mensagem de `2f81d0c` | RTX 4070 SUPER (runs xd-base-b, xd-wc1m) | "-5 ms/quadro" tambem no comentario de `scripts/play-foxhound.ps1:80` |
| TEXSPK_PASS_MS=8: media 39,4 -> 47,0 fps andando no mundo | `draw.rs` doc de `texspk_pass_ms` | RTX 4090, Ryzen 9 7950X3D, cap off | imagem pode atrasar 1+ quadro |
| PASSES_HOT=1: pior quadro 525 -> 145 ms; fps 29,1 -> 29,3 | `shadow.rs:1560-1595` | RTX 4090, 7950X3D | avisa que com threads > nucleos piora |
| SOFT_VIEWS: 20,1 s de map + 32,6 s de unmap em 143 s | mensagem de `fb838e8` | nao informado | e o custo ELIMINADO, nao o fps ganho |
| QUEUE_MARKS: threads esperavam 33-44 s de lock em 150 s | mensagem de `2ad55e6` | nao informado | sem fps |
| `8c1fa5d` 2,4% das amostras; `a7b8667` ~1 ms/quadro; `19720fe` 2,4%+alocacao | mensagens dos commits | perfil `y-prof60` (16 threads) | "not yet measured in the game" |
| HEAP_SYNC_AT_SUBMIT: Belobug tirou 2,4 ms de 4,5-5,2 ms; aqui a espera era 2,7-5,8 ms | mensagem de `d2e24b3` | RX/RTX (nao informado) | ja temos o equivalente |
| Linha do tempo RX 7900 XTX: 280 -> 124 -> 103 -> 75 -> 46-65 ms | `docs/findings.md` | i9-12900K, RX 7900 XTX | historico do que ja existe no nosso codigo |
| RTX 5080: ~35 fps, 28 ms; "the frame is the submitting thread's" | `docs/findings.md` (27/11) | Ryzen 9 9950X3D | idem |
| **RTX 5070 Ti Laptop: 383-410 ms mediana no mundo (Series X); baixar resolucao/DLSS nao muda; Striping do lock: GPU -24% mas fps 2,44 -> 2,36** | `docs/findings.md` (27-28/11) | i9-14900HX (nao X3D), 32 GB | **o unico dado em CPU Intel nao-X3D e muito ruim**: expectativa realista para o i5-9400F e MODESTA |
| "Two frames in flight end to end ... only one that can plausibly reach 15 fps at Series X" | `docs/findings.md` | idem | e uma ideia, nao codigo existente |

## 4. Sinais de alerta (seguranca)
Revisao estatica: `git ls-files`, `grep` de rede/processos/registro/persistencia, scripts `.ps1/.cmd/.py/.yml`, `build.rs`, `Cargo.lock`.
**Nada malicioso encontrado.** Pontos a saber (nenhum impede portar CODIGO de CPU; todos dizem respeito a baixar/rodar o repositorio inteiro):
1. **Binarios:** so 1 arquivo nao-texto rastreado: `crates/victory-formats/src/bcpack-tables.bin` (77.982 B); SHA-1 `9934387c...` IGUAL nas copias antiga, novo e freakshow (vem do upstream Marvisak, commit `2849477`). Nenhum `.exe/.dll/.zip` no repositorio.
2. **Downloads:** o programa (`apps/victory/src/play.rs`) e os `scripts/get-*.ps1`/`Get-*.cmd` baixam, via `powershell.exe -ExecutionPolicy Bypass`: DLLs da NVIDIA (Streamline 2.14.16, de `github.com/NVIDIA-RTX/Streamline/releases`; **sem verificacao de SHA-256 no `get-nvidia-sdks.ps1`**, so tag fixa), AMD FidelityFX (`raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK`; SHA-256 verificado), `D3D12Core.dll` do nuget.org (SHA-256 + assinatura Microsoft verificadas), e o **MFG Unlocker** (`github.com/dashdogy/MFG-Unlocker` v1.7.2; SHA-256 verificado) - **mod de terceiros, DLL carregada dentro do processo** (`load_mfg` -> `victory_hle::streamline::load_mod`), opcional, desligado por padrao, pergunta antes em RTX 20/30. Nada disso e necessario para os itens N1-N8.
3. **Execucao de comandos:** `Command::new` so para: `powershell.exe` (fetchers acima), o proprio `victory.exe` (subprocessos `shader-model`, `warm`, replays), `dxc` (compilador de shader), `git` (xtask). Sem `schtasks`, Run key, Defender, `bcdedit`, `netsh`, `setx` (so em comentario). Unico acesso a registro: leitura do TDR (`tdr.rs`). `Play-VIctory.cmd`/`play-gta6-framegen.ps1` copiam saves (backup) e sobem prioridade do processo - nada fora do esperado.
4. **Rede/telemetria:** nenhuma dependencia de rede no `Cargo.lock` (mesmos 89 pacotes do freakshow; sem reqwest/ureq/hyper/sentry/openssl); o codigo so tem stubs `WinHttp*` que RECUSAM host nao-loopback (`modules/net.rs`). `needs-logs.yml` e um GitHub Action que pede logs em issues (nao roda na maquina).
5. **Aviso nao-malicioso:** muito do codigo foi escrito por agentes (co-autor "Claude Opus 5.5"; varias mensagens dizem "not yet measured in the game"). Medicoes sao de 1-3 maquinas X3D; `docs/bug-journal.md` e um diario de agente com caminhos locais. Trate numeros como hipotese.
6. O README manda baixar um `victory.exe` pronto de Releases ("the file is not signed"). **Nao baixar esse binario**: ele nao e verificavel contra o codigo lido aqui. Se algum dia for preciso, compilar do codigo revisado.

## 5. Prioridade recomendada (um item por vez; sempre `VICTORY_*` desligado por padrao; backup `.orig`; medir `ms/frame`/"preparing"/"copying back" no F3)
1. **N1 (sem codigo)**: `TEXTURE_STAGE_MS=16`, `SYNC_FINE=1`, `TEXTURE_CATCHUP=0`, `RIPE_BLOCKS=0`; depois `CARD_BUFFERS_MIN_KB=64` (cuidado VRAM 8 GB). Uma por rodada.
2. **N2 WC_NO_BACK + MIN_KB=1024** (ataca nosso "copying back 25-32 ms"; ~230 linhas, 4 arquivos; comparar quadro fixo para detectar escurecimento).
3. **N3 DSTORAGE prioridade -1 / workers 3** (15 linhas; combina com 6c/6t saturado).
4. **N5a (wide wake) + N5b (FRESH_OPEN)** (pequenos e neutros); **N4 TEXSPK_PASS_MS=8**.
5. **N6 QUEUE_MARKS/QUEUE_BATCH** (se o log mostrar espera de lock da fila de texturas); **N7 SOFT_VIEWS=copies** (alto risco; so depois dos anteriores); **N8 memory stack** se houver stutter por RAM/VRAM.
Nao fazer: PASSES_HOT, LEAVE_OUT, WC_BAR, LAZY_VIEWS, ASYNC_QUEUE, FG/DLSS/menu (guardar a pasta para outro PC). FAULT_UNLOCKED/GUARD_HOT e INDIRECT_MERGE: adiar; antes testar COPY_BESIDE/STORE_BESIDE (docs-alvos-cpu 1.2).

Incerteza geral: os autores medem CPUs X3D com 96 MB de L3; o unico dado em Intel nao-X3D (i9-14900HX) ficou em ~2,4 fps no mundo. Nenhum item acima e garantia de ganho no i5-9400F; os que **eliminam** trabalho (N2, N5a/b, N7) sao os que podem baixar a CPU total de 6 nucleos saturados.
