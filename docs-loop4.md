# Loop 4: apartamento (7 fps), DROP 1843, pressao de commit, neve branca e SUB 89-122 ms

Nada foi rodado no jogo e NADA foi compilado em `bin\` (o `freak-play.exe` de 28/11 20:01 ficou intacto). Validacao so por `cargo check` e
`cargo test -p victory-gpu` em `target\` (445 ok; as 2 falhas antigas conhecidas de `indirect`, WARP). Backups `.orig` em `%LOCALAPPDATA%\Temp\loop4\`:
`draw.rs`, `host_panel.rs`, `residency.rs`, `pool.rs`, `ambient.rs`, `pipeline.rs`, `pipeline_make.rs`.
Legenda: **[MEDIDO]** lido de log/foto/arquivo desta maquina; **[CODIGO]** lido no codigo; **[HIPOTESE]** palpite.

## 0. Resumo (leia primeiro)
1. **O `logs\ultimo.log` do freakshow NAO tem dados de desempenho** [MEDIDO]: tem 2 KB (linha "In-game menu overrides" + uma excecao 0x80000003 do driver NVIDIA +
   "emulator exited with code 0 19:20:43"), `anterior.log` 67 bytes, porque o `config.txt` manda `VICTORY_LOG=error`. Por isso nao ha "left to commit" nem motivos de drop
   no log do freakshow. Os logs de verdade estao em `%LOCALAPPDATA%\VIctory\logs\` e sao de **outro clone** (`victory-nvidia-20261129-002736.log` 4,7 MB, 29/11 00:27-00:31, e
   `victory-nvidia-play-20261128-162133-12012.log` 6,4 MB, 28/11 16:21), com cache de pipelines frio (~1.000-1.400 "being made"). Uso-os como evidencia INDIRETA (mesmo `residency.rs`, mesmo `draw.rs`);
   o que vale para o freakshow esta marcado.
2. **A escuridao e a neve branca no apartamento sao, em primeiro lugar, o ajuste do menu, nao um bug novo** [MEDIDO + CODIGO]. `%LOCALAPPDATA%\VIctory\menu-settings.txt` (23:47) tem
   `VICTORY_AMBIENT=` (vazio = removido = "LIGHT ESTIMATE OFF"; isso remove ate a luz plana `constant:0.70` do launcher, que `LUZ=plana LUZ_NIVEL=0.70` do `config.txt` poria),
   `VICTORY_AMBIENT_AIR=` (removido), `VICTORY_BVH_BUILDER=` (raios desligados), `VICTORY_WATER_SKIP=1`. O proprio cabecalho de `ambient.rs:1-12` descreve o sintoma: sem o construtor de raios
   "o programa que resolve a luz difusa das sondas de tela deixa a luz do ceu fora de casa, **nada dentro de casa** (paredes pretas) e, em **blocos dos ladrilhos da imagem, o que a memoria das sondas guardava**" = os ladrilhos de lixo
   que aparecem como neve/faiscas. Teste primeiro: **LIGHT ESTIMATE = 0.8** no F1 (ou `VICTORY_AMBIENT=0.8`, e `VICTORY_AMBIENT_SPECULAR=1`, `VICTORY_AMBIENT_AIR=1.5`, que o log do outro clone mostra ligados).
3. **DROP 1843 constante e quase todo "de proposito"** [CODIGO + HIPOTESE forte, a confirmar com `VICTORY_DROP_WHY=1`]: com RAY TRACING off, cada despacho de `CS_RaytracingResolve` (~1.000 shaders), de `CS_ScreenProbes_ActivateRays` e as etapas do construtor
   de raios sao descartados de proposito (`pipeline/make.rs:91-128`, `draw.rs dispatch`). No log do outro clone, numa cena de 8.700 draws (como a sua, 8.717): **"1002 left out on purpose" por quadro, estavel** [MEDIDO, outro clone]. No barco os raios quase
   todos erram (ceu) e quase nao ha resolves; no apartamento todo raio acerta uma superficie e cada material tem seu despacho: 20x. Estavel em 1842/1843 entre as fotos = contagem deterministica; "being made" cairia com o tempo (o cache esta completo: 3455 feitos, 6 sem pipeline no aquecimento).
4. **SUB 89 -> 122 ms bate quase exato com PREP COPY + BACK + HEAP SYNC** [MEDIDO, fotos]: 31,1 + 37,5 + 22,3 = 90,9 (SUB 89,2); 58,9 + 41,8 + 27,2 = 127,9 (SUB 122,7). A oscilacao 89-122 vem quase toda do PREP COPY (+27,8 de +33,5 ms).
5. **Commit**: no outro clone, 29/11 00:29:00 `host memory pressure ... physical_free_mib=11184 available_commit_mib=683` (frame 2971) e 28/11 16:23:20 `3909 MiB` [MEDIDO, outro clone]: **11 GiB de RAM fisica livre e 683 MiB de commit**. O teto e o commit (RAM + arquivo de paginacao), como o loop 3 ja dizia.
6. Implementado (tudo atras de variavel, padrao = como antes): `VICTORY_DROP_WHY`, `VICTORY_PANEL_COMMIT`, `VICTORY_COMMIT_ADAPT`, `VICTORY_AMBIENT_TIDY`. Opcoes em `launcher\options-loop4.json` (**o launcher precisa carregar o arquivo**: `Freak-Launcher.ps1:185` so lista loop, loop2, loop3; nao editei).

---------------------------------------------------------------------------------------------------------------------------------------

## Ciclo 1: DROP 1843 em ambiente interno (por que 20x o barco)
**Evidencia**
- Foto 1 e 2: DROP 8717/8027 draws, 1842/1843 estaveis. Barco: 88-143 [loop 3, `anterior.log` de 28/11 com `dropped 88-111`, dos quais ~85 do construtor de raios e 3 de wave64].
- Onde o DROP e contado [CODIGO]: `draw.rs` `DROPPED`, incrementado em `dispatch` (builder desligado, sem pipeline do host, falha em `bind`), e nos 3 caminhos `draw`/`draw_indexed`/mesh quando `prepare` devolve falso (sem pipeline, falha em `bind`, sem buffer de indices).
  **Os `execute_indirect` descartados NAO entram** nesse numero (`draw.rs:4690-4720`), so na linha de log "N indirect".
- Quem decide "sem pipeline" [CODIGO]: `pipeline::host_pipeline` -> `make::ready` (`pipeline/make.rs:304`): `None` se `left_out` (de proposito), ainda sendo feito, ou recusado (shader que nao traduz).
  `left_out` (`make.rs:91-128`): `VICTORY_LEAVE_OUT`, `VICTORY_WATER_SKIP=1` (**ligado agora pelo menu**: agua "WATER LIGHT off" = os 2 shaders `5dc3b259..`/`6f225b64..` descartados), **`CS_RaytracingResolve` sem `VICTORY_BVH_BUILDER=1`** (comentario do autor: ~1.000 shaders) e `CS_ScreenProbes_ActivateRays`.
- Outro clone, cena de ~8.700 draws [MEDIDO, 29/11 00:30]: `dropped 800-1100 without a host pipeline (1100 being made) and 1900-2000 indirect (1002 of all these left out on purpose: ray-tracing passes without the structure builder)`. O "1002" aparece estavel em todas as cenas com varios milhares de draws, e 1002 ~ "~1.000 CS_RaytracingResolve".
- O ambiente interno multiplica: RT sem construtor = todo raio "acerta" (nada) e o titulo despacha um resolve por variante de material visivel; ao ar livre/barco os raios saem para o ceu (shader de miss, que roda).

**Candidato / o que fiz**
- `draw.rs` (novo `DROP_WHY`, `count_drop`, `drop_why()` perto de `DROPPED` ~960; chamadas nos 6 pontos que somam `DROPPED`), `pipeline.rs` (`drop_kind`), `pipeline/make.rs` (`drop_kind`), `host/panel.rs` (`I_DROP_WHY`, ultima linha do painel detalhado).
  **`VICTORY_DROP_WHY=1`**: a ultima linha do F3 detalhado (a das chaves P1/P5/FUSED/SYNC) vira `RT n OUT n MK n NO n OT n` = etapas do construtor / de proposito / sendo feito / nao traduz / outro (bind...). Uma soma atomica por descarte so quando ligado.
  Leitura: `OUT` alto + `MK`,`NO`,`OT` ~0 = DROP por desenho, sem perda alem do que o RT desligado ja tira; `MK` alto e fixo = pipelines que nunca terminam (confira PIPES na linha de cima; fila `VICTORY_PIPELINE_WORKERS`); `NO` = shader que nao traduz (rode com log `info` e `diagnostics` para o nome); `OT` = falha de bind (sem slots, sem view heap): visual quebrado.
- Ganho: nenhum de FPS (e diagnostico). Risco: ~nenhum. Corrige a duvida "e perda real?" antes de gastar tempo.
- **Correcao real** do que o DROP descarta: ligar o construtor de raios (`RAY TRACING (SLOW, BROKEN)` / `VICTORY_BVH_BUILDER=1`): lento e quebrado segundo o menu. Alternativa ja existente: `LIGHT ESTIMATE` (ciclo 3), que substitui o resultado dos raios.
**Descartados**
- **Pular a gravacao dos despachos descartados no `list/thin.rs`** (omitir `set_pipeline` + tabelas/constantes + `dispatch` quando o pipeline e "left out"): os argumentos de raiz do D3D12 persistem entre pipelines; um despacho seguinte que dependa de tabela/constante posta antes do descartado leria valores velhos (imagem errada). Ganho: so a CPU da thin (7,9 us/chamada x ~5 chamadas x 1.000 = ate ~40 ms somados em threads, NAO medido; so da para provar com `VICTORY_THIN_OPS=1`). Nao implementado; se a thin for o gargalo, o jeito seguro e contar so `DISPATCH`/`DISPATCH_X` de pipeline descartado e deixar o resto (economiza pouco).
- Contar descartes de `execute_indirect` em `DROPPED`: muda o numero historico do painel; fica so no log.

## Ciclo 2: pressao de commit (CMT 36,4 GiB, COMMIT 22,1 GiB, VRAM 6,6 de 7,0)
**Evidencia**
- Foto: RAM 26,2/31,9 GiB, CMT 36,4 GiB (carga de commit do sistema), processo 22,1 GiB. Sem o limite nao se ve a folga: `system_memory()` ja devolvia o limite (`host/panel.rs:456-470`) mas o painel jogava fora (`_`).
- Outro clone [MEDIDO]: `host memory pressure: limiting texture prefetch and idle upload storage ... physical_free_mib=11184 available_commit_mib=683 buffer_mirror_span_mib=1168 texture_staging_mib=68 game_filled_gpu_texture_mib=1782` (29/11 00:29:00); 28/11 16:23:20 `available_commit_mib=3909`. Nao ha "left to commit" no log (e do `copystat`, so diagnostics/`VICTORY_LOG=info`).
  O freakshow nao deixou log com isso; a unica contagem anterior e a do loop 3 (139 de 452 amostras < 1536 MB, minimo 303 MB, 27-28/11).
- O que o emulador faz [CODIGO, `residency.rs`]: `critical_commit()` = commit livre < `VICTORY_COMMIT_CRITICAL_MB` (1536) ou uma alocacao falhou (`E_OUTOFMEMORY`, +500 ms): `prefetch_limit` limita o upload de texturas a **16 MB/quadro** (`VICTORY_PREFETCH_CRITICAL_MB`; a 7 fps = 112 MB/s), pressao (fisica <= 3 GiB ou commit <= 4 GiB): 64 MB/quadro; `admit_texture_pass` recusa a passada inteira < 512 MiB;
  `allow_staging_growth` nao cria bloco novo de upload < 1024 MiB; e `pool::room` devolve **todos** os blocos ociosos de staging (limite 0) a cada segundo quando critico (`pool.rs:55`), o que obriga a recriar blocos de 64 MiB (e o commit sobe e desce).
  Os degraus: 1535 MiB livres = 16 MB/quadro igual a 600 MiB livres, e a 1,4 GiB nao havia motivo para tanto.
- Mapa de RAM do loop 2 (commit 19 GiB): 7,8 GB write-combined (buffers compartilhados/upload), 3,8 GB heaps do processo, 3,0 titulo, 1,7 janelas de memoria do titulo, 4,0 GB de pool de paginas do titulo (commit sem RAM). **Texturas nao ficam duplicadas em RAM e VRAM** (so staging transitorio; loop 2 secao 3 ponto 1).
**Implementado (`residency.rs`, `pool.rs`, `host/panel.rs`)**
- **`VICTORY_COMMIT_ADAPT=1`** (ou `=<MB>` para o teto): rampa em vez de degrau: o teto de prefetch critico vai de 16 MB (<= 512 MiB livres) ate 64 MB (1 = o teto de pressao) ou `<MB>` na linha critica (1536 MiB); e `critical_staging_keep()`: com >= 768 MiB de commit livre o pool de staging guarda 1 bloco ocioso em vez de devolver todos (nao recria a cada segundo). Funcao pura `adaptive_critical_cap` com teste (`the_adaptive_cap_is_a_ramp...`). Sem a variavel: identico.
  Ganho esperado [HIPOTESE]: ate 4x os MB de textura/s a 1,0-1,5 GiB de commit livre (roupas/superficies cinzas carregam antes); nada abaixo de 512 MiB (a protecao contra OOM fica igual). Risco medio: mais upload com commit curto; se fechar com OOM, desligue.
- **`VICTORY_PANEL_COMMIT=1`**: a linha RAM do F3 mostra `CMT usado/limite Lfolga` (GiB). Mostra a folga que decide o throttle. Risco nenhum.
- Sem mudar o arquivo de paginacao (a correcao completa continua sendo aumentar o arquivo de paginacao, decisao do usuario; o limite agora fica visivel no painel).
**Descartados**
- `EmptyWorkingSet`/`SetProcessWorkingSetSize`: reduz RAM residente, NAO commit; piora a GPU (paginas voltam por falta). `VICTORY_KEEP_FREED=0`, `VICTORY_INPLACE=1` (+`INPLACE_MB=2048`), `VICTORY_CARD_BUFFERS_MB` menor: ja existem (loop 2/3), mudam o trafego PCIe e a GPU (VRAM 6,6/7,0, "BOUND OTHER"): nao as liguei por padrao; testar uma por vez com `MEM_TAGS=1` (1 sessao).
- Liberar `texture_staging`/`buffer_mirror_span` por conta propria: `buffer_mirror_span_mib=1168` (o espelho dos buffers do titulo na RAM) e estrutural (`shadow.rs`); sem rotulo por alocacao nao ha corte seguro (loop 2 projeto 2 = `MEM_TAGS`).

## Ciclo 3: neve branca nas superficies e escuridao interna
**Evidencia**
- Cadeia da luz indireta [CODIGO, `ambient.rs`]: o titulo calcula a luz difusa com `CS_ScreenProbes_TemporalResolve_*` (`Role::Resolve`); sem raios (BVH_BUILDER off) esse programa deixa 0 dentro de casa e, em blocos de ladrilhos, a memoria velha das sondas. `VICTORY_AMBIENT` (estimativa a partir do que a tela mostra, 64x36 celulas) **levanta** a luz a uma estimativa e a **limita** a `most`=4x a estimativa (`raise` no HLSL, `was *= min(1, top/has)`).
  Com LIGHT ESTIMATE off nem a limitacao roda: os ladrilhos de lixo passam inteiros = faiscas/neve brancas, e as paredes ficam como o titulo as deixa = pretas. [MEDIDO: `menu-settings.txt` do usuario, `VICTORY_AMBIENT=` vazio.]
- `VICTORY_NAN_SCRUB=1` (ligado no `config.txt`) [CODIGO, `lower.rs:12274-12290`, `12478-12510`]: troca por 0 NaN/inf em cores de pixel shader e em stores float. **NAO cobre** o lixo desta cadeia: a memoria das sondas e luz FINITA e alta (blocos de memoria alheia), nao NaN; e o `ambient.rs` ja descarta NaN/inf nos seus passes (`keep`, `reflect_light`). Descartado como causa.
- Outras hipoteses [HIPOTESE, ordem de plausibilidade]: (a) reflexo/RT desligado: `REFLECTION ESTIMATE` off => reflexos sem raio recebem o ceu de `CS_RayMiss` (10-30 contra 0,01-0,1 do quarto, `ambient.rs:36-44`) = reflexos ESTOURADOS e azulados em superficies lisas; e um candidato forte para "branco" em paredes brilhantes; ligado por `VICTORY_AMBIENT_SPECULAR=1`. (b) wave64 lower: so afeta a agua (nao ligado no menu, `WATER_SKIP=1` deixa os 2 shaders de fora); nao e a causa do interior. (c) escala 0.58 + upscaler proprio (`OWN_UPSCALER`): o ruido do `raise` (usa ruido de ordem por pixel `noise` para espalhar as 4 sondas e amostras de 12 direcoes) e mais visivel em resolucao baixa; sem denoiser proprio aqui. (d) precisao: `pack` RGB9E5 limita ao intervalo [0,65408]; nao e a fonte.
**Implementado**
- **`VICTORY_AMBIENT_TIDY=1`** (ou numero = parcela da estimativa; `ambient.rs`: `tidy()`, `on()`, `after()`, e uma linha no HLSL `light[p] = air < 0.0 ? pack(was) : pack(max(was, found))`): com `VICTORY_AMBIENT` off e raios off, roda as mesmas passadas (keep, place, gather, raise) mas so **limita** a luz que o titulo deixou ao que o quarto poderia mandar, sem levantar. As paredes continuam escuras (como o titulo deixa), a neve some. Custo de GPU = o da estimativa (nao medido); `air < 0` e o sinalizador (o campo `air` e do programa `AIR`, nao usado em `raise`); `strength`=0 (sem vincos).
  Ganho: so imagem (ruido); risco baixo-medio: o HLSL mudou uma linha; se nao compilasse, `pass()` falha e TODAS as estimativas ficam off (cai no comportamento do titulo); o teste `ambient::tests::the_passes_build` passou, mas ele sai cedo sem placa de teste: nao provei que compila na sua GPU.
- **Recomendacao sem codigo (primeiro teste)**: LIGHT ESTIMATE 0.8 + REFLECTION ESTIMATE ON no F1 (ou as 3 `VICTORY_AMBIENT*` acima). Se o motivo de desligar era FPS: as passadas do estimador sao de tela cheia, mas no apartamento a GPU esta a 47% (CARD IDLE 71.9 ms) e **o gargalo e a CPU**; GPU sobrando.
**Descartados**: mudar a escala do ruido/denoiser (nao ha); somar `constant:` no TIDY (e o que o `constant:0.70` do launcher ja faz); `NAN_SCRUB` mais agressivo (nao e NaN).

## Ciclo 4: SUB 89-122 ms com 8,7 mil draws
**Evidencia (fotos, ms)**
| | foto 1 | foto 2 |
|---|---|---|
| SUB | 89,2 | 122,7 |
| PREP COPY | 31,1 | 58,9 |
| BACK | 37,5 | 41,8 |
| HEAP SYNC | 22,3 | 27,2 |
| soma dos tres | 90,9 | 127,9 |
| THR / BOUND | CPU 100% / OTHER-WAITS | 90% / CPU SUBMIT |
A soma dos tres cobre 100% do SUB; a variacao 89->122 vem de PREP COPY (+27,8 ms). Em `host.rs:8330-8387` o PREP COPY e o tempo de parede de `refresh_front` (refresh das copias da memoria do titulo, em `wide_each` com `VIEW_THREADS=3`); em `8225-8290` `Host::update` conta `shadow.update`. BACK = `COPY_BACK[0]` (comparar na placa, buscar, juntar: `host.rs:5040-5080`, `6030-6070`).
Num apartamento cada draw le constantes/vertices da memoria do titulo que mudaram (copias de titulo "a refrescar"): mais draws = mais spans (o loop 2 contou 5.567 de 6.522 refrescos que "nao copiam nada" e mesmo assim passam pelo `nothing_new` e pelo journal).
Outro clone (cena de ~9.000 draws, cache frio) [MEDIDO]: `preparing: copies 15-20 ms (~45 MB), copying back 11-47 ms (0,5 MB)`: BACK grande com so 0,5 MB e custo de ESPERA/compare, nao de bytes.
**Candidatos (nada novo escrito; so o que ja existe, sem compilar)**
1. **`VICTORY_FRONT_PLAN=1`** (`host.rs:8339-8387`, `many = spans.len() > 256 || (front_plan() && spans.len() + due.len() >= 4)`): pergunta "nao mudou nada" nas threads de apoio, nao uma a uma na thread que submete. `config.txt` NAO o tem. Alvo direto do PREP COPY. Ganho [HIPOTESE, fork sley]: 3-6 ms. Risco baixo-medio. Primeiro a testar.
2. **`VICTORY_STATE_DEDUP=1`** + `VICTORY_THIN_OPS=1` na rodada de medida (loop 3 secao 4): a CPU esta em 100% e a thin traduz ~30 mil chamadas; 1-3% [HIPOTESE].
3. Medir PREP COPY por componente: `VICTORY_LOG=info` (o build play tem `diagnostics`) (linhas `copies`, `refreshes`, `FLUSHES`): quais buffers (spans) pagam; a foto nao diz.
4. BACK de 37-42 ms: depende do `CARD_*` (`CARD_STEPS=2`, `CARD_REHASH_RUNS=1`, `WIDE_BACK=1`); `VICTORY_BARRIER_TEST=groups` so como cronometro (a imagem erra) para ver quanto do BACK e espera por barreiras do titulo (849/quadro no barco, loop 2).
**Descartados**: aumentar `*_THREADS` (CPU ja 100% em 6 nucleos sem HT: piora); `VICTORY_PORT_GUARD`/`PORT_DESCRIPTORS` (risco alto, loop 2); omitir a gravacao dos despachos descartados (ciclo 1: risco de imagem); reduzir resolucao alem de 0,58 (a GPU esta a 47%, nao e o limite). **Teto**: com SUB 89-122 ms o limite e a CPU (6 nucleos), ~8-11 fps; nao ha 30 fps por este caminho.

---------------------------------------------------------------------------------------------------------------------------------------

## Variaveis, na ordem de teste (uma por rodada; as 4 primeiras novas precisam do exe recompilado por voce)
0. **Sem recompilar**: F1 -> LIGHT ESTIMATE 0.8 e REFLECTION ESTIMATE ON (neve/escuro); `VICTORY_FRONT_PLAN=1` (PREP COPY); arquivo de paginacao maior; `VICTORY_LOG=info` por uma sessao (para o log ter "memory pressure"/"left to commit"/motivos de drop).
1. `VICTORY_DROP_WHY=1` + `VICTORY_PANEL_COMMIT=1` (so painel; ler `RT/OUT/MK/NO/OT` e `CMT x/y Lz` no apartamento).
2. `VICTORY_COMMIT_ADAPT=1` (olhar `L` do painel e se roupas/superficies carregam mais rapido; se OOM, tire).
3. `VICTORY_AMBIENT_TIDY=1` com LIGHT ESTIMATE off (so se quiser o escuro do titulo sem neve).
4. `VICTORY_STATE_DEDUP=1`, depois `VICTORY_THIN_OPS=1` para medir.

## Arquivos tocados
`crates\victory-gpu\src\draw.rs`, `pipeline.rs`, `pipeline\make.rs`, `residency.rs`, `pool.rs`, `ambient.rs`, `host\panel.rs`; `launcher\options-loop4.json` (novo); este documento. `Freak-Launcher.ps1`, `options*.json` existentes e `Play-Freak.cmd` nao foram tocados (o launcher precisa carregar `options-loop4.json`; hoje carrega so ate `options-loop3.json`).
Nao verificado no jogo: o painel (linha RT/OUT/MK/NO/OT cabe em 43 colunas por construcao), o ramp de commit, o HLSL do `TIDY`.
