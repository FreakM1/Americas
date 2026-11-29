# Loop 2: candidatos de CPU achados no historico do clone VIctory-NVIDIA-trustno1 (HEAD 9ce3cf9)

Estudo SO DE LEITURA (nenhum codigo do freakshow editado; nada do clone executado: so `git log/show`, `diff`, `grep` e scripts de leitura
meus em `%TEMP%`). Todo ganho citado e do AUTOR do commit, em outra maquina, e NAO foi medido aqui. Hashes: `git -C ..\VIctory-NVIDIA-trustno1 show <hash>`.
Os commits aparecem duplicados no historico (merges de linhagens): cito um hash so.

## 0. Metodo e limites
- 1485 commits (23 a 28/11/2026). Varri: `git log` completo com corpo (11.230 linhas), mensagens com numeros (ms, fps, %), chaves `VICTORY_*` do historico (288) contra as do freakshow (433),
  funcoes `fn` do clone que nao existem no freakshow (618 nomes), diff por arquivo (host.rs 2065 linhas de diferenca, draw.rs 2008, descriptor/host.rs 1502, xmem.rs 1223, watch.rs 970, shadow.rs 916, resource.rs 875) e,
  para cada commit nao-merge, a fracao das linhas adicionadas que ja existem no freakshow (script de presenca; so pista, confirmei na mao cada candidato por funcao/chave).
- Achado de estrutura: os commits ate ~25/11 ("local", fxceless, Marvis, codec_d, PRs de 23-25/11) ja estao quase todos no freakshow (presenca 0,7-1,0): mesma linhagem.
  A lacuna esta nos commits de 26-28/11 (foxhound "agent/*", PRs de terceiros) e em 3 correcoes que o HEAD do clone NAO tem mais (trocou de base em 4db4277) mas o historico guarda: TEXBACK_ASYNC (2d1dc38), MAP_RUNS antigo (4180818), `scripts/rt_off_hashes.txt` (77e13a9).
- Os numeros dos autores vem de CPUs X3D de 8+ nucleos (Ryzen 7 7800X3D + RTX 4070 SUPER = maquina "foxhound"; 9800X3D + 5070; 9950X3D + 5080; 12900K + 7900 XTX; 14900HX + 5070 Ti Laptop). So 3 commits trazem hardware de 6 nucleos (marcados **[6N]**): i5-12400F (Intel, 6c/12t) + RTX 3060 (Indy2l) e Ryzen 5 9600X + RTX 5080. Nenhum e i5-9400F (6c/6t sem HT).
- Seu `logs\ultimo.log` (28/11 14:47, cena do barco, 11,2 fps, 88,9 ms/quadro) e a regua usada abaixo.

## 1. Onde o custo esta no SEU log (para ligar cada candidato a um numero)
| Linha do log (28/11 14:47) | Valor | Candidatos que atacam |
|---|---|---|
| frame line | 88,9 ms = 56-60 preparing + 36-43 "copying back" (8,5 MB); 3926 draws; GPU 1-4 ms | tudo e CPU |
| thread de submissao | 17,1 submissoes/quadro, 46,3 ms user + 7,7 ms kernel dentro delas, 11,9 ms esperando o lock de submissao | - |
| preparing (detalhe) | 6,3 write watch; 11,7 bytes sob escritas dos flights (106.898 runs); 26,2 nos passos das listas (refreshes 16,2 em 36 flushes de ~7.400, ~6.400 "known to copy nothing"); 3,4 snapshots; 10,1 copias no cartao | WC_NO_BACK (so ligar), A2 |
| locks dos trackers (todas as threads) | **guards: 131 esperas = 34,77 ms por quadro**; ranges 1,41; journal 1,12-1,30 | A2 (GUARD_HOT/REST), A6 (FAULT_UNLOCKED) |
| write watch | 253 askings, 5,8 ms; **242 blocos tornados read-only/quadro, 3,3 ms esperando guardas, 3,8 ms trocando protecao** | A2, A6 |
| relay | 17,3 flights em 7,2 landings; thread de copy-back: 15,6 ms esperando o cartao, 11,0 ms fetch, **68,1 ms "landing in all"** | WC_NO_BACK (so ligar), A4 |
| passada dos heaps | 10,7 ms olhando slots + 3,4 spans + 9,6 texturas; "textures picked by index: 5.937 waiting, 63.572 passed over unmapped" | A5 (lock da fila), QUEUE_MARKS/BATCH (so ligar) |
| list::thin | 32.157 chamadas em 239,5 ms (todas as threads) = 7,4 us cada | passo 0 (THIN A/B) |
| memoria | 19.139 MB privados, **1.646 MB restantes para commit**, 1.523-1.548 host lists vivas, 4.190 copias de buffers | A7 (memory stack) |
| **shapes de views colocadas** | 475 -> 567 -> 8.421 (14:29) -> **1.422.020 (14:47)**: ~1.300 novas por segundo dentro do mundo | **A3** (teto de 4.194.304 em ~54 min; depois "frame rate cai pela metade") |

## 2. Passo 0: o que JA existe (rodadas 4-7 ou codigo antigo) e so falta LIGAR ou TESTAR (nao entra no ranking)
Seu `logs\config.txt` (14:07) mostra tudo isto em 0/default.
| Item | Valor medido pelo autor | HW | Como |
|---|---|---|---|
| `VICTORY_QUEUE_MARKS=1` + `VICTORY_QUEUE_BATCH=1` (2ad55e6, abf1020; portados na rodada 5, desligados; o autor os liga por padrao) | A/B do merge 2ff3e4a: ligado gameplay **33,9 ms (p95 34,7)** / cutscene 38,8; desligado 39,5 (p95 54) / 40,4. Outras threads esperavam 33-44 s de lock em 150 s | 7800X3D + 4070 SUPER | `set VICTORY_QUEUE_MARKS=1` e `..._BATCH=1` no .cmd; uma por rodada; comparar `ms/frame` e "passada dos heaps" |
| `VICTORY_WC_NO_BACK=1` + `_MIN_KB=1024` (2f81d0c) | gameplay 38,3 -> 33,3 ms; cutscene 47,3 -> 36,3; p95 205 -> 142; thread mais ocupada 57 -> 47 % | 4070 SUPER (DLSS Quality) | ataca seus 36-43 ms de "copying back"; cuidado com cena escura (sem o minimo as cutscenes escurecem) |
| `VICTORY_FRESH_OPEN=1`, `VICTORY_BATCH_REUSE=1` (a7b8667, 19720fe) | ~1 ms/quadro; 2,4 % da thread de submissao + alocacao | perfil de 16 threads | so ligar |
| **`VICTORY_GUARD_REST=<us>`** (codigo ja existe, `watch.rs:1330-1352`, padrao 3000 us) | n/d. Autor: 321-1017 blocos read-only e ~330 faltas/quadro, "quase todo bloco tornado read-only e escrito de novo" | - | teste sem codigo: `10000`, depois `30000` (um bloco que acabou de ser escrito descansa mais antes de ser guardado de novo; nada se perde, so copia mais em cada asking). Medir "guards N waits X ms" e "blocos tornados read-only" |
| **`VICTORY_THIN=0` / `VICTORY_JOIN_PARTS` vazio** (A/B) **[6N]** | commit 5986a64 (Ryzen 5 9600X 6 nucleos + RTX 5080): com THIN=1 e JOIN_PARTS=8 **14 fps** (e cabecas sumidas); com os dois desligados **21-28 fps**. Nos 12900K/16 nucleos THIN ajuda (75 -> 68 ms) | 6N AMD | seu `list::thin` gasta 239,5 ms/quadro de thread em 4 threads de 6 nucleos. Teste unico: `VICTORY_THIN=0` (e `JOIN_PARTS=0`); 1 ponto de dado, nao garantia |
| medir mapeamento do titulo (decide o A1) | - | - | `VICTORY_DSTORAGE_LOG=%TEMP%\stream.log` (ja existe, `dstorage.rs:716-760`); linhas `M` por segundo: chamadas e ms de map/unmap/split/commit e copias de page mapping (`xmem::map_costs`) |

## 3. RANKING (top 10 de portes NOVOS)
Criterio: ataca (1) thread de submissao, (2) copias de memoria do titulo, (3) contencao de locks; depois ganho medido pelo autor, esforco e risco. Ganho "esperado no i5-9400F": desconhecido em todos; marquei so o que o seu log sustenta.

### 1. A2 - GUARD_HOT (71fb272) depois do teste GUARD_REST  [locks + faltas de escrita]
- O que faz: bloco que o titulo escreve de novo logo apos descansar passa a descansar mais (`VICTORY_GUARD_HOT=<ms>`, 50 ms se so `VICTORY_AB` o nomeia), em vez de ser re-guardado (VirtualProtect na thread do titulo + outro na nossa, sob o lock dos guardas). Um bloco em descanso e dado como escrito em todo asking, entao nenhuma escrita se perde (copia-se mais).
- Ganho do autor: nenhum numero de FPS; so a medida do problema: 321-1.017 blocos tornados read-only e 323-331 faltas/quadro; no 3f55056 "252 de 281 ms das threads do titulo na falta de escrita eram ESPERA do lock dos guardas". **Autor deixou desligado.** Seu log: 34,8 ms/quadro de espera no lock dos guardas, 242 blocos/quadro: mesma familia.
- Temos? NAO (`GUARD_HOT` ausente). Temos `GUARD_REST` (7bc7c07), que e a versao global e curta (3 ms).
- Esforco: ~70-110 linhas, 1 arquivo. Risco: medio-baixo (mais bytes copiados por refresh; sem perda por projeto).
- Receita: `watch.rs` do freakshow: `Guards.opened: HashMap<usize, Instant>` (l.1389) vira `(Instant, Duration)`; `Guards::rests` (l.1398) usa `rest.max(hot)`; `Guards::opened()` (l.1403) calcula `hot` quando o bloco reabre dentro de `descanso_anterior + keep`; funcao `hot()` com `VICTORY_GUARD_HOT` (modelo: `rest()` l.1342); em `title_memory_changed` descartar entradas `hot` do range remapeado. Ver `git show 71fb272 -- crates/victory-gpu/src/watch.rs` (o diff assume `open_unlocked`: no freakshow use o ponto onde `Guards::opened` e chamado pelo tratador). Teste do autor: `a_block_written_again_and_again_rests_longer`. Variavel nova, desligada.

### 2. A1 - SOFT_VIEWS=copies (fb838e8 + a83bc91; contadores 9cb55c7)  [copias/kernel + lock do espaco de enderecos]
- O que faz: views das copias de page mapping (`CopyPageMappingsBatchX`) nao viram `MapViewOfFile3` ate algo tocar (falha de pagina materializa; GPU le pelas paginas da secao). Cada map custa 45 us e cada unmap 93-110 us atras de um lock do kernel que as trocas de protecao dos guardas tambem usam.
- Ganho do autor (a83bc91, "main path", 7800X3D + 4070 SUPER, nao Intel): **cutscene mediana 66,6/63,3/66,0 -> 39,2/39,3/40,9 ms; gameplay 60,1/72,6/35,6 -> 35,4/36,4/34,7 ms**; p95 181 -> 57; segundos acima de 100 ms 20 -> 0; copias de page mapping 35,1 s -> 2,0 s por 140 s; unmaps 322.253 (31,9 s) -> 155.387 (10,1 s). Launcher do autor: `VICTORY_SOFT_VIEWS=copies`. E o MAIOR ganho medido do clone.
- Temos? NAO. Rodada 5 e N7 do `docs-victory-nvidia-novo.md` ja o descartaram por risco; mantenho como #2 porque o ganho e o maior, **mas so depois de medir** (secao 2: log `M`). Regra de decisao: se mapeamento + copias de page mapping passarem de ~300 ms por segundo de uma thread (ou do lock), portar; se forem despreziveis no barco, descartar.
- Esforco: ~1.000-1.300 linhas, 5 arquivos (`xmem.rs` +616, `watch.rs` +273, `host.rs` +101, `texture.rs` +28, `lib.rs` +6); xmem.rs do freakshow difere 1.223 linhas do clone (conflitos manuais). Risco ALTO (falha de pagina -> materializar; "Not covered" no corpo: chamada do titulo com memoria dessas como argumento; LAZY_VIEWS anterior rodou a 2 fps).
- Receita: `git show fb838e8` (+ `9cb55c7` para o contador). Funcoes: `xmem::soft_views/soft_read/soft_since/materialize_for/title_virtual_query/title_virtual_protect`, `watch::use_soft_views/soft_view_guards/title_memory_made_real/books`, `host::read/read_sparse` usando `xmem::soft_read`, `texture::committed`. Forca `VICTORY_MAP_THREADS=1` (voce ja usa). Backup `.orig`, interruptor `VICTORY_SOFT_VIEWS=copies` (padrao desligado), testes `xmem`/`watch` do patch.

### 3. A3 - views colocadas: shapes sem padding + teto de entradas orfas (4eead67, 144aca0, 89fd936)  [crescimento sem fim -> cliff em sessao longa]
- O que faz: (4eead67, PR #58 do JMAN730) as palavras 1 e 13 da descricao de recurso de 56 bytes sao lixo de pilha: a mesma view entrava com bytes diferentes e virava um shape novo; (144aca0) palavras de view nao usadas pela dimensao (3 e 9) zeradas; (89fd936) entradas "sem dono" da tabela de views mantidas no maximo `VICTORY_OWNERLESS_VIEWS` (padrao 1.048.576; 0 = todas).
- Ganho do autor: cliff, nao ms: shapes cheios (2^22 = 4.194.304) em meia hora; depois cada view vira entrada guardada ate o fim: **34,9 milhoes de entradas e 16,7 GB apos 70 min, FPS cai pela metade ao passar da RAM**. 144aca0: 131.392 e 36.413 valores distintos de padding em 1 milhao de shapes.
- Temos? NAO (`placed_resource_words`, `placed_view_words`, `ownerless_cap` ausentes). No SEU log os shapes sobem ~1.300/s no mundo (1,42 M em 18 min): bate o teto em ~54 min dentro do mundo.
- Esforco: ~230 linhas, 1 arquivo (`descriptor.rs` +50/+76/+103, `resource.rs` +3) com testes do autor. Risco baixo-medio (4eead67 muda a chave das views: 502f54c diz "views leak, confetti on faces" corrigido; ficar de olho em manchas).
- Receita: `descriptor.rs` do freakshow: `shape_of` (l.1127) e `Views::shape` (l.1146, `SHAPES` l.1071); aplicar os 3 commits em ordem 4eead67 -> 144aca0 -> 89fd936 (`git show <hash> -- crates/victory-gpu/src/descriptor.rs crates/victory-gpu/src/resource.rs`). 89fd936 com interruptor `VICTORY_OWNERLESS_VIEWS` (padrao pode ficar 0 = como antes ate testar).

### 4. A4 - TEXBACK_ASYNC (2d1dc38, PR #7 do Indy2l)  **[6N Intel]**  [copying back / lock]
- O que faz: a thread que "landa" os flights so copia os texels do read-back; esperar o lock contra mudanca de mapeamento (`watch::title_memory_reading`), tilar e escrever na memoria do titulo vai para uma thread propria que escreve so a copia mais nova de cada alocacao (o titulo le o quadro anterior no maximo).
- Ganho do autor: **i5-12400F + RTX 3060, 16 GB, Series S 540p**: a parte de texturas do landing ficava em 1-2 ms/quadro e **124-416 ms nos quadros em que o mundo carrega** (esperando o lock; "dois a dez mapas de agua de 350 KB por quadro"), e o landing de TODAS as submissoes esperava junto. Sem numero de fps do patch isolado. O patch tambem adiciona a linha "read-backs and lists per frame" (mede onde vai o seu "copying back").
- Temos? NAO (`VICTORY_TEXBACK_ASYNC` ausente; o HEAD do clone nem tem mais, so o historico). O texback do freakshow e quase igual ao pre-patch (`texback.rs` difere 30 linhas).
- Esforco: ~190 linhas, 3 arquivos (`texback.rs` +163 `Landing`, `write`, `Writer`, `writer()`; `land.rs` +20 constantes `stat::RB_*`/`TB_*`; `host.rs` +9). Risco medio (escrita atrasada de 1 quadro; perde copias intermediarias; thread nova).
- Receita: `texback.rs:201 land` vira `land` + `write`; manter o aviso "uma vez por tipo" do freakshow (l.235-260) dentro de `write`; `host.rs:4014 read_backs` ganha tempos; `VICTORY_TEXBACK_ASYNC=1` liga (padrao 0). Primeiro porte so a linha de medicao (sem a thread) para ver quanto do "landing in all 68 ms" e textura.

### 5. A5 - fila de texturas: ordenar fora do lock + uma leitura da view por slot (2de963d, 13dca45)  [contencao de lock]
- O que faz: (2de963d) `TextureQueue::due` ordenava ~40.000 slots COM o lock da fila (1-5 ms por passada); agora so reune os devidos e o censo sob o lock e ordena depois. As threads de gravacao do titulo (cada copia de descritor anota o slot nessa fila) e as threads de heap-view esperavam esse tempo. (13dca45) a passada lia o registro/view do slot duas vezes sob o lock de leitura da tabela de views (SHOW_AFTER=1, que voce usa): **outras threads esperavam 86-383 ms por 5 s numa cutscene**.
- Ganho do autor: so as medidas acima (7800X3D); comportamento neutro.
- Temos? NAO: `descriptor/host.rs:1180` `due` ordena sob o lock (chamado em `texture_slots_due` l.1995 e `texture_slots_due_known` l.2005); `draw.rs:3109` le a view de novo (`if shows_other || late { descriptor::view(handle) }`).
- Esforco: ~60 + 5 linhas, 2 arquivos. Risco muito baixo (neutro; teste do autor `due_and_census` == `census`).
- Receita: `git show 2de963d` (`due_and_census`, `struct Due`, `Due::order`) adaptando tambem `texture_slots_due_known` (rodada 5); `git show 13dca45` (`held.clone()` no ramo `shows_other || late`). Sem interruptor (neutro), ou `VICTORY_QUEUE_DUE_OUTSIDE=1` se quiser A/B.

### 6. A6 - FAULT_UNLOCKED (3f55056)  [locks; so se o 1 nao bastar]
- O que faz: a falta de escrita abre o bloco guardado SEM o lock dos guardas (bit OPENING; quem acha o bit espera ate 100 us e vai pelo caminho com lock; o proximo dono do lock "assenta" as notas).
- Ganho do autor: o diagnostico (252 de 281 ms eram espera; trabalho proprio da falta: 8 us na mediana); **nenhum A/B de FPS; deixou desligado e fora do launcher**.
- Temos? NAO. Seu log: 131 esperas / 34,8 ms por quadro no lock dos guardas.
- Esforco: ~600 linhas (`watch.rs` +559, `switch.rs` +26 macro `asked_for!`, `titlewrite.rs` +26, `faultbook.rs` +4), testes com 8 threads incluidos. Risco ALTO (escrita perdida = corrupcao silenciosa). So depois de A2 e com `cargo test -p victory-gpu watch` limpo (rodar com `--test-threads=1`: ha um teste global do `watch` que ja falha em paralelo, ver rodada 5).
- Receita: `git show 3f55056`; interruptor `VICTORY_FAULT_UNLOCKED=1`; ler `scripts/faultbook.py` (d900cb8, so leitura) para analisar `VICTORY_FAULT_BOOK`.

### 7. A7 - memory stack (64d4931, 63b902f): ALLOCATOR_TRIM, SLOT_EVICT, BUDGET_PACK, LIST_POOL_IDLE_S  [memoria/estabilidade; nao e CPU de regime]
- O que faz: recria alocadores de lista (D3D12 nunca devolve memoria: "1.600 listas seguravam ~2,3 GB"), devolve copias de texturas ociosas sob pressao (SLOT_EVICT_PERCENT 85, MB 256), empacota budgets indiretos de 256 B em slabs de 64 KiB (602 buffers = 37 MB). Ligado por padrao no HEAD (63b902f).
- Ganho do autor: so memoria (docs `windows-memory.md`, 8 GB: commit do Windows perto do limite).
- Temos? NAO (so `VRAM_BUDGET_MB`, rodada 5). **Seu log: 1.523 host lists vivas e 1.646 MB para commit** (limite proximo): casa com o sintoma.
- Esforco: ~600-900 linhas (`resource.rs` +356, `host.rs` +492 parcial, `list.rs` +84, `descriptor/host.rs` +73, `pool.rs`), codigo GPL do skornuta. Risco medio (SLOT_EVICT mexe em residencia de textura). Vale se houver stutter por RAM/commit em sessao longa; aumentar o pagefile (docs `windows-memory.md`) e a alternativa sem codigo.
- Receita: `git show 64d4931 -- crates/victory-gpu/src/{resource,host,list,pool}.rs crates/victory-gpu/src/descriptor/host.rs` (separar so as 4 chaves; o commit mistura agua/PS4/menu).

### 8. A9 - MAP_RUNS (9cb55c7; ideia original 4180818)  [kernel do streaming]
- O que faz: um run de paginas contiguas do heap em tiled vira UMA view (2 chamadas de sistema em vez de 2n). Nota: a versao de 25/11 (4180818, "13 % da thread principal do titulo ao andar, profile cpu-1") foi trocada pela de 26/11, **desligada por padrao** pelo autor.
- Ganho do autor: so a medida do problema (unmap ~110 us por view numa cutscene; 13 % da thread do titulo andando).
- Temos? NAO (`VICTORY_MAP_RUNS` ausente; `xmem.rs:1297 map_alias`, `:1321 map_aliases` mapeiam pagina a pagina). Alternativa maior: A1.
- Esforco: ~70-170 linhas, `xmem.rs` apenas. Risco medio (cortar a reserva do titulo; se falhar, nada muda por projeto).
- Receita: `git show 9cb55c7 -- crates/victory-hle/src/modules/xmem.rs`; `VICTORY_MAP_RUNS=1`. Medir antes com o log `M` (secao 2).

### 9. A8 - perguntas ao Windows e refreshes "exact" (36c4c37, 6b3960d, 3cb7b8f)  [CPU pequena]
- O que faz: (36c4c37) `texture::staged(_, ask)` fazia QueryWorkingSetEx em toda textura da passada (20.000-57.000 a cada 5 s); so recursos criados em endereco do titulo (`resource::at_title_address`) podem perder memoria, so esses perguntam; (6b3960d) para esses, responde pelas views das paginas fisicas (<1 us contra 3 us/135 us/647 us); (3cb7b8f, `VICTORY_EXACT_NO_WAIT`) refresh exato le pelo kernel antes de esperar o remapeamento.
- Ganho do autor: **"real but small"**: pergunta ao Windows 271 ms por run inteiro -> 91-189 ms (4732b46); a queda esperada de 400-700 ms por 5 s NAO apareceu; quadro de gameplay igual (33,8/34,0 vs 33,2/33,5 ms). EXACT_NO_WAIT: 808 de 866 ms de refresh num segundo de cutscene, mas so com `TEXTURE_NO_WAIT=1` (voce usa 0; seu log: "0,0 ms waiting for title memory to hold still").
- Temos? NAO (`at_title_address`, `EXACT_NO_WAIT` ausentes; temos `mapped_bytes` por views, `texture.rs:1814`).
- Esforco: ~45 + 60 linhas, `texture.rs`/`resource.rs`. Risco baixo. Prioridade baixa: ganho pequeno medido.
- Receita: `git show 36c4c37 6b3960d` (aplicam juntos em `texture.rs:1709 staged`). Pular 3cb7b8f.

### 10. A10 - buffers de 64 KiB feitos adiante (ahead.rs, parte de 64d4931)  [cargas de cena]
- O que faz: uma thread de baixa prioridade faz pares de buffer (host + cartao; ~0,8 ms cada, dois recursos committed esperados) durante as logos e guarda ate 1.024; `VICTORY_BUFFERS_AHEAD=<n>` (padrao 4096; 0 desliga).
- Ganho do autor: o 1o quadro de cena 3D fez 3.450 buffers e passou 2,8 de 4 s neles (run full1, 4070 SUPER + 7800X3D); durante o streaming ~1.000/s sao feitos pelas threads que o quadro espera.
- Temos? NAO (`ahead.rs` nao existe). Efeito e de CARGA/stutter, nao do regime do barco.
- Esforco: arquivo novo 165 linhas + ganchos (`host.rs` `shared_buffer`/`uav_buffer`, `shadow.rs` `want_card`, `lib.rs`). Risco baixo-medio.
- Receita: copiar `ahead.rs`, `mod ahead;` em `lib.rs`, ganchos conforme `git show 64d4931 -- crates/victory-gpu/src/ahead.rs crates/victory-gpu/src/host.rs crates/victory-gpu/src/shadow.rs`.

## 4. TABELA COMPLETA
Legenda temos: NAO = ausente; EQV = equivalente ja no freakshow; ON = no freakshow e ligado; OFF = portado e desligado. [6N] = hardware de 6 nucleos.

| ID | Commit(s) | O que faz | Ganho citado pelo autor / HW | Temos? | Esforco | Risco | Receita (arquivo/funcao/variavel) |
|---|---|---|---|---|---|---|---|
| A1 | fb838e8, a83bc91, 9cb55c7 | SOFT_VIEWS=copies | cutscene 66 -> 39 ms, gameplay ~60-72 -> 35 ms; page mapping 35,1 -> 2,0 s/140 s; 7800X3D + 4070 SUPER | NAO | ~1.000-1.300 l, 5 arq | ALTO | xmem.rs/watch.rs/host.rs/texture.rs; `VICTORY_SOFT_VIEWS=copies`; medir `M` antes |
| A2 | 71fb272 (+ env GUARD_REST) | blocos reescritos descansam mais | so o problema: 321-1.017 blocos RO, ~330 faltas/quadro | NAO (GUARD_REST EQV curto) | ~70-110 l, 1 arq | medio-baixo | watch.rs `Guards::opened/rests`, `hot()`; `VICTORY_GUARD_HOT` |
| A3 | 4eead67, 144aca0, 89fd936 | shapes sem padding; teto de entradas orfas | 34,9 M entradas/16,7 GB em 70 min; FPS /2 | NAO | ~230 l, 1 arq | baixo-medio | descriptor.rs `shape_of`/`Views::shape`; `VICTORY_OWNERLESS_VIEWS` |
| A4 | 2d1dc38 | read-back de textura escrito por thread propria | landing de textura 124-416 ms em quadros de streaming; i5-12400F + 3060 **[6N Intel]** | NAO | ~190 l, 3 arq | medio | texback.rs `land/write/Writer`; `VICTORY_TEXBACK_ASYNC` |
| A5 | 2de963d, 13dca45 | ordena slots devidos fora do lock; uma leitura da view | 1-5 ms/passada sob lock; 86-383 ms/5 s de espera na tabela de views; 7800X3D | NAO | ~65 l, 2 arq | muito baixo | descriptor/host.rs `due_and_census`; draw.rs:3109 |
| A6 | 3f55056 | falta de escrita sem o lock dos guardas | 252 de 281 ms eram espera (diag); sem A/B | NAO | ~600 l, 4 arq | ALTO | watch.rs `open_unlocked/settle`; `VICTORY_FAULT_UNLOCKED` |
| A7 | 64d4931, 63b902f | ALLOCATOR_TRIM, SLOT_EVICT, BUDGET_PACK, LIST_POOL_IDLE_S | so memoria (1.600 listas ~2,3 GB) | NAO | ~600-900 l, 5 arq | medio | resource/host/list/pool; 4 chaves |
| A8 | 36c4c37, 6b3960d, 3cb7b8f | menos QueryWorkingSetEx; refresh exact sem espera | pergunta 271 -> 91-189 ms/run ("small"); gameplay igual | NAO | ~105 l, 2 arq | baixo | texture.rs `staged`, resource.rs `at_title_address` |
| A9 | 9cb55c7 (4180818) | MAP_RUNS: uma view por run de paginas | 13 % da thread do titulo andando (profile); autor deixou OFF | NAO | ~70-170 l, 1 arq | medio | xmem.rs `map_alias(es)`; `VICTORY_MAP_RUNS=1` |
| A10 | 64d4931 (ahead.rs) | buffers de 64 KiB feitos adiante | 2,8 de 4 s do 1o quadro 3D; 4070 SUPER | NAO | ~220 l, 4 arq | baixo-medio | ahead.rs + ganchos; `VICTORY_BUFFERS_AHEAD` |
| A11 | 28f6e25 | INDIRECT_MERGE: junta ExecuteIndirect consecutivos | nenhum numero; autor deixou OFF; so contadores "could join" | NAO | ~825 l, 5 arq | medio | indirect/merge.rs; so a linha de contadores primeiro |
| A12 | 21b040d | desiste da reserva de render-target quando os alvos assentam | 160-990 MB "guardados para alvos que nunca vieram" enquanto milhares de texturas esperavam (4070 SUPER 1440p) | NAO | ~54 l, 3 arq | baixo | resource.rs `room_for_targets_*`; `VICTORY_CARD_ROOM_FOR_TARGETS_SETTLE_MS` (20000); relevante a seu `CARD_ROOM_FOR_TARGETS_MB=1800` fixo |
| A13 | 19720fe (resto) | um unico `copy_spans` (1 percurso) | hash tables 2,4 % da thread de submissao (16 threads) | parcial (BATCH_REUSE OFF) | ~114 l, host.rs | baixo-medio | host.rs; so se BATCH_REUSE nao bastar |
| A14 | 77e13a9 (historico) | `scripts/rt_off_hashes.txt`: 1.034 hashes (CS_RaytracingResolve x1000 + 34 sombras com raios) via `VICTORY_SKIP_PIPELINES` | sem ms; "raios todos erravam", salas brancas por angulo; mantem as passadas de probe | NAO (so o seu PULAR_PASSES de 10 hashes) | 0 linhas de codigo: `git show 77e13a9:scripts/rt_off_hashes.txt` | medio (IMAGEM; a luz estimada do freakshow pode depender delas) | teste unico; requer build com `diagnostics` (o `play` tem); menos dispatches = menos lista/hash na CPU |
| A15 | 9fed897 | linha "frame meter": mediana, p95, p99, pior, >50/>100 ms | medicao (stutter 30,7 ms mediana/p99 60) | NAO | ~35 l, host.rs | nulo | util para comparar rodadas (media de FPS esconde stutter) |
| A16 | 5986a64 | **THIN=1+JOIN_PARTS=8 piora em 6 nucleos** | 14 fps vs 21-28 fps; Ryzen 5 9600X **[6N]** | EXISTE (so A/B no .cmd) | 0 | - | ver passo 0 |
| A17 | 78e99b9 | corte do 1o pedaco do compare paralelo satura no inicio do span | corretude (diferencas do 1o pedaco nunca achadas) | NAO (`scan_boundary` ausente) | ~29 l, shadow.rs | baixo | correcao, nao perf |
| A18 | 1d3b414, 47747d6 | tabelas dinamicas devolvidas ao heap certo; lista dividida devolve slots | vazamento de slots dinamicos (corretude/longa sessao) | NAO | ~6 + 54 l | baixo | descriptor/host.rs; seu log: "10.161 tables asked, 0 refused" (sem sintoma ainda) |
| A19 | 91df493, ee3fb52 | PRELUDE_UPLOADS, SHOW_NEW_LATER | NAO e CPU: pisca/device loss; autor os liga | NAO | ~270 + ~150 l | medio-alto | rodada 4 ja os adiou; so se aparecer device removed/pisca |
| A20 | 8625c3a, 5dda41d | TABLED_REREAD, QUEUE_HOST_TEXTURES=0 | chain z1: C 37,2/40,2 e D 36,4/41,8 ms **piores** que A (33,9/38,8) | NAO | ~36 + ~9 l | - | NAO portar |
| A21 | 66f7e54, d2e24b3 | HEAP_SYNC_FIRST / HEAP_SYNC_AT_SUBMIT | espera 2,7-5,8 ms/quadro | EQV (PORT_JOURNAL_HEAPS, OFF) | - | - | seu log: espera pelos heaps 0,3-0,6 ms: sem ganho |
| A22 | 2203538 | copias de buffers/janelas dimensionadas pelo budget de VRAM | 3 fps -> 21-25 fps (4070 SUPER, budget 11,2 GB) | EQV (seu `CARD_BUFFERS_MB=1536` no .cmd) | - | - | budget 7,0 GB: janelas = 0; nada a fazer |
| A23 | 8e9f11d | `KNOWN` do UPCOPY_CHECK libera copias mortas | diagnostico | NAO | 35 l | nulo | so diag (UPCOPY_CHECK off) |
| A24 | 7fa0e95, 24a479d etc. | static samplers fora da biblioteca; BVH_MISS | imagem/GPU | - | - | - | BVH_MISS ja existe (BVH_MISS); samplers = imagem, nao CPU |

### Ja existe no freakshow (conferido; nao portar de novo)
`HELPER_PRIORITY` (80c70b7: `cores.rs:279`, "on unless 0", i5-12400F 6N: 8,6 -> 9,6 fps, heap wait 6,2 -> 2,5 ms); 5b36758 (filler-twins: `resource.rs:3128 VICTORY_FILLER_STATS`, desligado); 4e94c2b (DirectStorage uma view por run: `xmem.rs write_physical`); 73d776b (PR #79 checar textura 1x por submissao); 05ee438 (refresh paralelo, `wide_refresh()`); 441446d (`CARD_TOUCHED_LIST`, OFF; so ajuda com muitas copias: seu log tem 1-85); 8c1fa5d (acordar so as threads necessarias, rodada 5); WIDE_FILLS, HEAP_SYNC_ASIDE, HEAP_PASS_ASIDE, REFRESH_AHEAD, SNAPSHOT_POOL, QUICK_MIRROR, LIST_VIEWS, BIND_CACHE, DECLARE_ONCE, GUARD_REST, OPEN_ONE_VIEW, LAND_ECHO, UNDER_WORDS, PAGE_PARTS, PATCH_WAITS/CLZERO (todos com o mesmo padrao ligado do clone: conferi a leitura das chaves nos dois arvores); PRs de tradutor de terceiros (TG0000, EatCodeSleep2, Devin: presenca 1,00).
Unicos padroes que diferem do clone (varredura de chaves): QUEUE_MARKS, QUEUE_BATCH, FRESH_OPEN (o clone liga; voce desliga) e MNK (outro sentido).

## 5. Descartados e por que
- PASSES_HOT, WC_BAR, LAZY_VIEWS, ASYNC_QUEUE=plan, MAP_THREADS=auto (16 threads "mapeiam o mesmo numero de paginas e o quadro piora", 4e99544), ASYNC_SUBMIT off, SHADER_OPT=127 ("sem ganho", findings.md): sem ganho ou piora no autor / em muitos nucleos.
- Docs de findings do 14900HX (383-410 ms): "baixar resolucao nao muda" e "striping do lock: GPU -24 %, FPS 2,44 -> 2,36": reforca que lock de mapeamento e submissao dominam e que A1/A6 so valem se o seu log mostrar o custo.
- DLSS/FG/MFG/menu/launcher: fora do escopo (outro PC).
- Nada no clone ataca diretamente o `relay`/"fetches de pedacos de copias do cartao" (11 ms) nem os 11,7 ms de "bytes sob escritas dos flights" alem do que ja existe (UNDER_WORDS, AVX2).

## 6. Ordem sugerida (uma por rodada; compilar `tools\Build-Native.cmd play`)
0. Sem codigo, uma por rodada: QUEUE_MARKS+BATCH, WC_NO_BACK+MIN_KB, `GUARD_REST=10000` (depois 30000), A/B `THIN=0`, e uma sessao com `VICTORY_DSTORAGE_LOG` para decidir A1/A9.
1. A5 (65 linhas, neutro) + A3 (sessao longa) + A15 (medicao).
2. A2 (GUARD_HOT) se o passo 0 mostrar que GUARD_REST mexe nos "guards N waits".
3. A4 (so a linha de medicao primeiro; depois a thread).
4. A1/A9 so se o log `M` mostrar mapeamento caro; A6 so se A2 nao bastar; A7 se commit < ~1 GB ou stutter por RAM.
Comparar sempre: `ms/frame`, "preparing", "copying back", "guards N waits X ms", "242 blocos tornados read-only", "shapes of placed views kept".

## 7. Verificacao e limites honestos
- Nada foi compilado nem rodado. Linhas/arquivos sao do `git show --stat` do clone (podem divergir ao portar: o freakshow difere de 970 a 2.065 linhas por arquivo grande).
- "Temos? NAO" foi conferido por grep de chave E de funcao no freakshow (`crates`, `apps`); "presenca" (fracao de linhas adicionadas ja existentes) e so pista.
- Hardware: o clone nao traz nenhuma medicao em i5-9400F/Intel 6c/6t. Os marcados [6N] sao os unicos de 6 nucleos (12400F, 9600X); a 5986a64 e UM ponto de dado com bug de cabeca sumida junto.
- A hipotese de que seu cliff de 54 min vem dos shapes (A3) e extrapolacao do ritmo de 1.300/s do seu log e do corpo de 4eead67/89fd936; nao testei sessao longa.
