# Loop 5: pier (7 fps), WAIT CARD 38 ms, "TOP SETTLE: TITLE READ" 37.7 ms, GPU 56.5 ms a 640x360

Nada foi rodado no jogo e NADA foi compilado em `bin\` (`freak-play.exe` de 28/11 20:01, 12.469.248 B, intacto). Validacao so por `cargo check -p victory-gpu --features diagnostics`,
`cargo check -p victory --features diagnostics` e `cargo test -p victory-gpu --lib` em `target\` (446 ok; as 2 falhas antigas conhecidas de `indirect`, WARP).
Backups `.orig` em `%LOCALAPPDATA%\Temp\loop5\`: `host.rs.orig`, `host_panel.rs.orig`, `draw.rs.orig`, `texback.rs.orig`.
Legenda: **[MEDIDO]** da foto/arquivo desta maquina; **[CODIGO]** lido no codigo; **[HIPOTESE]** palpite. Sem rodada no jogo todo ganho abaixo e hipotese.

## 0. Resumo (leia primeiro)
1. **WAIT CARD 38,2 ms e TITLE READ 37,7 ms sao a mesma espera** [MEDIDO + CODIGO]. `WAIT CARD` = `I_STOOD` (a thread de submissao parada esperando; `host.rs` `relay_wait`/`settle` somam em `stood()`); `TOP SETTLE` = o maior de `LATE_WAITED[2..=10]`; `TITLE READ` = `WHY_READ` (`host.rs:2868`).
   37,7 de 38,2 ms: sobram 0,5 ms para as outras 8 razoes (SYNC SUBMIT, CARD DONE, VALUE WAIT, SHADER WROTE, OWN STEP, LISTS FULL, BOTTOM PIPE, FENCE WAIT). Por isso "fila cheia / limite de quadros em voo / ring de upload" (tarefa 2) estao descartados
   pelos proprios numeros da foto: `LISTS FULL` (`late_most`, 256 listas) seria `WHY_MOST`, `FENCE WAIT` seria `WHY_FENCE`; nenhum ganhou o destaque. SENT 17,5 / SETTLE 1,0: so 1 settle por quadro, mas de 37 ms.
2. **TITLE READ NAO e "waiting for title memory to hold still"**. Esse e o `HOLD` da linha `TEX REF ... HOLD` (`I_RF_HOLD`, refresh de textura esperando o write watch; HOLD/ASK nao vieram na foto). TITLE READ e: com voos (submissoes ja enviadas a placa e ainda nao
   "aterrissadas") no ar, a PROXIMA submissao tem um passo que le na CPU memoria do titulo que os shaders de um voo podem escrever (copia de buffer do titulo, preenchimento de memoria de upload, textura, copia no lugar); o conteudo ainda nao voltou da placa,
   entao a thread espera o voo aterrissar (`host.rs` `submit`, `late_blocked` -> `blocked_by` `host.rs:3112` -> `relay_wait(WHY_READ, ...)` `host.rs:3514`). Nao existe "limite maximo de espera": a espera nunca expira (expirar = ler memoria velha = imagem/fisica errada).
3. **Por que 37 ms agora e 0 antes** [CODIGO + HIPOTESE, nao ha log desta cena: `VICTORY_LOG=error`]. O que mudou entre as fotos antigas e esta, e esta nos arquivos: o `menu-settings.txt` atual tem `VICTORY_WATER_SKIP=` (vazio = removido = **WATER LIGHT ON**) e `VICTORY_AMBIENT=0.8` (**LIGHT ESTIMATE ligado**); nas fotos do loop 4 estava `WATER_SKIP=1` e `AMBIENT=` vazio.
   Com WATER LIGHT ON os 2 computes de agua (`5dc3b259...`, `6f225b64...`, loop 3) deixam de ser descartados e passam a rodar (~15 ms de GPU pela estimativa do autor; escrevem buffers do titulo que o titulo le), e no pier ha ainda os mapas do oceano (`texback.rs`: 256x256 R32F/R32G32F)
   declarados como escritos. Cada um deles entra em `line.written` e qualquer leitura da CPU nessa faixa na submissao seguinte espera o voo todo. **Qual deles** so o novo `VICTORY_SETTLE_WHO` diz (ciclo 1).
4. **A espera inclui um "rabo" que a leitura nao precisa** [CODIGO]. O `relay_wait` so acorda em `LINE_LANDED.notify_all()` no FIM de `relay_land` (`host.rs` ~5158, depois de "landing: read-backs, telling the title": tiling de texturas com `title_memory_reading()`, `card_done`,
   `release_tables`, escritas bottom-of-pipe e sinais de fence). A memoria escrita pelos shaders ja esta no titulo antes disso (`hand_back.merge()` + `copy_back_done`). O autor mediu o tiling esperando o lock 124-416 ms (`docs-loop2-candidatos.md` A4).
5. **GPU 56,5 ms a 640x360 e custo fixo** (resolucao nao e) [CODIGO + MEDIDO]: `config\launcher-env.cmd` = `ESCALA=0.5`, `VICTORY_WINDOW_MAX/DISPLAY_MODE=1280x720`, series-s => 640x360 internos. Os 4 hashes do FSR 4 nao deveriam rodar (ciclo 3); `PULAR_PASSES=0`. Fixos conhecidos: agua (WATER LIGHT ON), estimador de luz (`ambient.rs`, grade 64x36 + passadas de tela), sombras, oceano, particulas.
6. Implementado (tudo atras de variavel, padrao = como antes; **precisa de recompilar `freak-play.exe` por voce**): `VICTORY_SETTLE_WHO`, `VICTORY_LAND_EARLY`, `VICTORY_READ_HEAP_FIRST`, `VICTORY_TEXBACK_ASYNC`, `VICTORY_WATCH_SHADERS`. Opcoes em `launcher\options-loop5.json` (**o launcher precisa carregar o arquivo**: `Freak-Launcher.ps1` so lista ate `options-loop3.json`; o loop4 tambem esta pendente; nao editei).

---------------------------------------------------------------------------------------------------------------------------------------

## Ciclo 1: TITLE READ 37,7 ms (tarefas 1 e 2)
**Evidencia**
- Foto: `THR WORK 70.4 | WAIT CARD 38.2`, `CARD IDLE 79.3 | BEHIND US 34.0`, `SENT 17.5 | SETTLE 1.0`, `TOP SETTLE TITLE READ 37.7`. A thread trabalha 70 ms e espera 38 (=108 ms de 135,8; o resto e `PREP`/lock). A placa fica 79 ms ociosa (CARD 42%): enquanto a thread espera um voo
  aterrissar a fila da placa esvazia e nada novo e enviado: e a espera que mantem a GPU ociosa, nao o contrario.
- Pecas no codigo [CODIGO]: configuracao ativa (`config\launcher-env.cmd`): `LATE_WAIT=3`, `RELAY=2` (`relay_exact`: so espera os voos que declararam aquela memoria, nao todos), `RELAY_COPY=1`, `PLACED_READERS=1`, `FILL_TITLE=2` (preenchimentos pequenos <= 64 KiB onde nenhum shader escreveu nos ultimos 600 quadros nao bloqueiam), `JOIN_PARTS=8`
  (`joinable` ja separa uma parte que le o que a anterior escreve), `CARD_STEPS=2` (copias de buffer feitas na placa atras dos voos: `card_steps::copied_read`).
- Variaveis que ja existem e seguem sendo as unicas do assunto: `VICTORY_LATE_WAIT_LISTS` (256; `WHY_MOST`, nao e o caso), `VICTORY_LATE_WAIT_WRITES`, `VICTORY_FILL_TITLE=1` (mais agressivo que o 2: tambem solta preenchimento se o titulo escreveu desde que a pagina foi levada; so teste se o diagnostico apontar `FIL`),
  `VICTORY_PLACED_READERS` (ja 1), `VICTORY_JOIN_PARTS`. Nao ha `VICTORY_SETTLE_*`/`VICTORY_ASK_*` de espera maxima: `VICTORY_ASK_ONCE/EARLY` sao do write watch (HOLD), outra coisa.
**Implementado**
1. **`VICTORY_SETTLE_WHO=1`** (`host.rs` `READ_US`, `READ_KIND`, `read_kind` em `blocked_by`/`late_blocked`, tempo em `submit`; `host/panel.rs`, `I_READ`): quando o TOP SETTLE do F3 e TITLE READ, a linha vira `RD BUF a FIL b TEX c PLC d CRD e` (ms por quadro por quem leu:
   BUF copia de buffer do titulo, FIL preenchimento de upload, TEX textura/plano de video, PLC copia no lugar, CRD copia de host do que uma copia na placa escreveu). Custo: um `Instant` por submissao bloqueada. Risco: nenhum. Ganho: nenhum; diz qual atacar: BUF/FIL/PLC => faixa declarada larga demais ou titulo le o que a GPU escreveu;
   TEX => `texback`/oceano ou textura montada de memoria escrita por shader; CRD => `CARD_STEPS=2` (tente `VICTORY_CARD_STEPS=1` so como cronometro).
2. **`VICTORY_LAND_EARLY=1`** (`host.rs` `land_early`, `Line.released`, bloco depois de `DONE` em `relay_land`, `late_met_known`): com o relay, ao fim do merge (memoria dos shaders ja no titulo, `copy_back_done` feito) as faixas `back` dos voos em aterrissagem saem de `line.written` (as `texture_back_ranges` ficam declaradas ate o fim) e `LINE_LANDED` acorda quem espera.
   A thread de submissao prepara enquanto o relay termina read-backs/escritas/fences. As faixas liberadas ficam em `released` so para `late_met_known` (espera por valor de memoria continua exatamente como era). Ganho [HIPOTESE]: o tamanho do rabo (read-backs + escritas + sinais) por espera; so se o rabo for grande (tiling esperando lock) vale ms. Risco medio: a submissao
   seguinte le memoria do titulo enquanto o relay ainda escreve **destinos de read-back de buffers pequenos** (`backs`, ex. exposicao) e valores bottom-of-pipe, que nao estao em `written` (nem antes o bloqueio olhava para eles; a espera longa os cobria por acidente). Sintoma de erro: exposicao/brilho piscando, agua/barco com fisica estranha. Desligue se acontecer.
3. **`VICTORY_READ_HEAP_FIRST=1`** (`host.rs` `heaps_first`, `begin_heaps`, ordem em `submit`): o round dos registros dos heaps (`descriptor::begin_sync_heaps`, ja feito por thread propria) e pedido ANTES de esperar os voos, nao depois; roda ao lado da espera. Pedir antes e seguro: o round cobre tudo que o titulo escreveu ate ali
   (maior ou igual ao que a submissao exige). Ganho [HIPOTESE]: ate HEAP SYNC (6,2 ms na foto) por submissao que espera, limitado pelo tamanho da espera. Risco baixo.
**Descartados**
- **Limite de espera adaptativo / ignorar a espera apos X ms**: ler memoria que o voo ainda nao devolveu = corromper (cenarios do autor: parede desenhada, objetos pretos, barco afundando). Nao implementado.
- **Ignorar o settle de regioes que a GPU "nao escreve"**: `written` ja e por faixa declarada; o sobredeclarado ("heap de 174 MB declarado inteiro", comentario de `fill_is_titles`) so e conhecido por tipo de leitura; reduzir a declaracao sem o contrato do shader e risco de imagem. O `FILL_TITLE` ja e a versao segura para fills.
- **Settle parcial / aterrissar primeiro a faixa pedida**: o relay aterrissa um voo por vez, em ordem (garantia de que um voo posterior nunca chega antes); aterrissar so a faixa lida reordenaria o pipeline do `shadow.rs`/`card_back`: >300 linhas, nao arriscado sem poder rodar.
- **Mover a preparacao do `refresh_front`/`ask_once` para antes da espera**: dependem de `copy_back_done`/da memoria aterrissada; so o round dos heaps e independente (feito acima).
- `VICTORY_LATE_WAIT_WRITES=0`, `LATE_WAIT_LISTS`: outra razao de settle (nao e a do painel).

## Ciclo 2: WAIT CARD 38,2 ms: por que a thread de submissao espera a placa (tarefa 2)
- Provado pela foto no ciclo 1 (37,7 de 38,2 = TITLE READ). Nao e fila cheia (`LISTS FULL`), nem fence do titulo (`FENCE WAIT`), nem present (`SYNC SUBMIT`, `LATE_WAIT=3` ja libera o present: `late_free_present`).
- Nao ha "limite de quadros em voo" no `host.rs`: o unico limite de voos e `late_most()` = 256 listas (`relay_wait(WHY_MOST)`); o ring/heap de upload nao entra em `stood()`.
- Entao as alavancas sao as do ciclo 1 (`LAND_EARLY`, `READ_HEAP_FIRST`) e do ciclo 4 (`TEXBACK_ASYNC`, que encurta o rabo do aterrissar). Se a leitura vier de WATER LIGHT ON, a alavanca mais forte e uma so e SEM codigo: ver o ciclo 3 (WATER LIGHT off tira a escrita E ~15 ms de GPU).
**Descartado**: aumentar `late_most`, mudar `QUEUE_*` (so contencao de lock), `VICTORY_LATE_PRIORITY` (a espera e de GPU, a prioridade da thread helper nao muda isso; o helper pode ser testado -1, nao mede aqui).

## Ciclo 3: GPU 56,5 ms com escala 0,5 (tarefa 3)
**Evidencia**
- `config\launcher-env.cmd`: `ESCALA=0.5`, `CONSOLA=series-s`, `VICTORY_WINDOW_MAX=1280x720`: a imagem interna e 640x360. A GPU a 42% de uso e 56,5 ms **com** 640x360 mostra custo fixo (nao e resolucao).
- OWN_UPSCALER: `victory-loader/src/hooks.rs:41-52` troca por NOP o `cmovne` em `RVA 0x7e9426` (so no exe `b99f876b...` 1.0.2.1 e com os bytes `0F 45 C1` exatos): o titulo escolhe sempre o upscaler proprio (6) em vez de FSR no perfil series-s. `launcher-env.cmd` e `menu-settings.txt` tem `VICTORY_OWN_UPSCALER=1` e `PULAR_PASSES=0`
  (sem `VICTORY_SKIP_PIPELINES`). O patch loga `title resolution levers ... applied=N` (nivel `info`; hoje `VICTORY_LOG=error` esconde): com escala + upscaler esperado `applied=3` (28/11). **Em teoria os 4 hashes nao rodam; nao ha prova nesta foto.**
- Os 4 hashes sao as passadas `fsr4_model_v07_fp8_no_scale_pass2/5/9/11` (loop 3): 15-18 ms cada na rodada de medida de 27/11 (cena e config antigas). Se rodassem, so os 4 somariam ~65 ms > 56,5 ms: **a soma ja diz que nao rodam todos juntos** [HIPOTESE: se a GPU total e 56,5 ms, no maximo uma parte].
**Implementado**
- **`VICTORY_WATCH_SHADERS=1`** (`draw.rs` `WATCHED`, `watched_names`, `parse_watched` + teste, `count_watched` em `dispatch`; `host/panel.rs` `I_WATCH`): a ultima linha do F3 detalhado (a das chaves P1/P5/...) mostra `8cbd 0.0 8b43 0.0 47d8 0.0 5282 0.0` = despachos por quadro dos 4 hashes do FSR 4
  (ou `VICTORY_WATCH_SHADERS=<hash>,<hash>`, 16 hex, ate 4). Sem `MEDIR=gpu` (que desliga os voos: `late_stage` = 0 com `VICTORY_GPU_TIMING`, mudaria o comportamento medido). Conta so `dispatch` direto (nao `execute_indirect`/mesh); o FSR 4 e dispatch direto no log de 27/11. Risco: nenhum; custo: 1 comparacao de texto por despacho so quando ligado.
  Se `drop_why` tambem estiver ligado, a linha dele tem prioridade.
- Leitura: todos `0.0` => FSR 4 fora; GPU 56,5 ms e outra coisa (abaixo). Algum `> 0` => o patch `OWN_UPSCALER` nao pegou (exe diferente/bytes diferentes: ver `applied=` com `VICTORY_LOG=info`) e o gargalo de GPU e o FSR 4: use `PULAR_PASSES` e aceite a imagem (loop 3: 5 estraga).
**Custos fixos candidatos a medir (uma troca por foto, no mesmo ponto do pier)** [HIPOTESE, ordem de plausibilidade]:
1. **WATER LIGHT off** (`VICTORY_WATER_SKIP=1`): deixa de rodar `5dc3b259`/`6f225b64` (~15 ms estimados no `pipeline/make.rs:60-64`, "blocos escuros possiveis") e **tira a escrita declarada que provavelmente faz o TITLE READ**. Foi a unica das 4 configuracoes que mudou entre as fotos "boas" (0,0) e esta. Teste primeiro, sem recompilar (F1).
2. LIGHT ESTIMATE (`VICTORY_AMBIENT=0.8`): passadas `keep/place/gather/raise` de tela cheia; compare com a opcao off no mesmo ponto.
3. Sombras/oceano/volumetricos do titulo: nao ha chave nossa (so `VICTORY_LEAVE_OUT` por hash; exige log `info` + `diagnostics` para ver nomes). Nada a cortar sem quebrar imagem.
**Descartados**: reduzir mais a escala (nao e a resolucao); mexer nos hashes do FSR 4 (loop 3: o custo e a rede neural, nao a traducao).

## Ciclo 4: BACK 40,4 ms e TEXBACK_ASYNC (tarefa 4)
**Evidencia**
- `WC_NO_BACK=1` + `WC_NO_BACK_MIN_KB=1024` **ja estao ligados** (`config\launcher-env.cmd:96-97`): nao ha ganho novo aqui; `WIDE_BACK=1`, `CARD_REHASH_RUNS=1`, `CARD_STEPS=2`, `RELAY_COPY=1` tambem.
- O que o `BACK` do painel mede [CODIGO]: `COPY_BACK[0]` e acrescentado em `relay_land` (`host.rs:~5077`) **no fim do merge** (`landing.elapsed()`), ou seja, e o tempo da thread do relay ate a memoria dos shaders estar no titulo, e **inclui esperar a placa rodar o voo e as buscas ("FET")**, nao so bytes copiados.
  BACK de 40 ms com DIFF pequeno e esperar GPU/fetch: loop 4 ja tinha lido "BACK grande com so 0,5 MB e espera/compare, nao bytes".
- **Importante, honestidade**: o tiling de textura (`texback::land`) roda em `read_backs`, **depois** de `COPY_BACK[0]` ser somado. Logo `TEXBACK_ASYNC` **nao reduz o numero BACK do painel**. Ele encurta o rabo do aterrissar (`RELAY_STATS[4]` e quanto o titulo espera ate o fim), que e o que a espera de TITLE READ/WAIT CARD enxerga hoje (ciclo 1, ponto 4).
**Implementado: `VICTORY_TEXBACK_ASYNC=1`** (`texback.rs`: `asynchronous`, `WAITING`, `writer`, `land` (novo) / `land_now` (o corpo antigo, intacto), `#[derive(Clone)]` em `Back`, `ASYNC_STATS`; ~70 linhas; a receita de `docs-loop2-candidatos.md` A4 sem `land.rs`/`host.rs`)
- `land(back)` guarda uma copia de `Back` (clona o `ID3D12Resource` do read-back, nao copia texels) numa fila e acorda a thread `victory-texback`; so a copia MAIS NOVA por alocacao (`range().0`) e escrita; a thread chama `land_now` (mesma validacao de `ticket`, mesmo `title_memory_reading()`, mesmo tiling e `copy_mapped`).
  Se a thread nao subir, escreve na hora (como antes). Log `info`: "written by their own thread ... written/replaced/us".
- Ganho [HIPOTESE]: em quadros onde os mapas de agua sao aterrissados esperando o lock contra mudanca de mapeamento (autor: 124-416 ms), a thread do relay nao espera mais; a espera da submissao por TITLE READ cai se a faixa `texture_back_ranges` era a bloqueadora. Nenhum numero de FPS do patch isolado nem do autor.
- Risco medio: o titulo pode ler os mapas um voo atrasado (o comentario de `texback.rs` ja diz "um read entre dois ve o quadro anterior"); se barcos afundarem/tremerem, desligue. A ordem relativa de varias texturas e mantida; copias intermediarias da mesma alocacao sao perdidas (so a mais nova importa). Um `Back` mantem o buffer de read-back vivo ate ser escrito (alguns centenas de KB).
- Descartado: copiar os texels na thread de aterrissagem (custo de memoria sem necessidade; o buffer de read-back e unico por lista e imutavel depois de rodar).

---------------------------------------------------------------------------------------------------------------------------------------

## Variaveis, na ordem de teste (uma por rodada, mesmo ponto do pier, foto do F3; as novas precisam do exe recompilado por voce)
0. **Sem recompilar**: F1 -> WATER LIGHT **off** (WATER_SKIP=1): olhe GPU, TOP SETTLE, WAIT CARD, FPS. Depois religue e teste LIGHT ESTIMATE off no mesmo ponto. (Se WAIT CARD sumir com WATER LIGHT off, a causa esta achada.)
1. `VICTORY_SETTLE_WHO=1` + `VICTORY_WATCH_SHADERS=1` (so painel; no pier com WATER LIGHT on, anote a linha `RD ...` e a linha `8cbd ...`).
2. `VICTORY_READ_HEAP_FIRST=1` (baixo risco).
3. `VICTORY_TEXBACK_ASYNC=1` (se `TEX` ou o oceano forem a leitura; veja barcos).
4. `VICTORY_LAND_EARLY=1` (por ultimo; risco medio; so com `RELAY=2`).
5. Se `FIL` dominar: `VICTORY_FILL_TITLE=1` (ja existe). Se `CRD`: `VICTORY_CARD_STEPS=1` so como cronometro.
Reverter: ponha a variavel em vazio/0; ou restaure os `.orig` de `%LOCALAPPDATA%\Temp\loop5\`.

## Arquivos tocados
`crates\victory-gpu\src\host.rs`, `host\panel.rs`, `draw.rs`, `texback.rs`; `launcher\options-loop5.json` (novo; 5 opcoes, tab `performance`, effects `stability`/`fps`/`cpu`, level `advanced`; o launcher precisa carregar o arquivo); este documento. `Freak-Launcher.ps1`, `options*.json` existentes, `Play-Freak.cmd` e `bin\` nao foram tocados.
Nao verificado no jogo: as 5 variaveis (nenhuma foi executada), o texto das linhas novas do painel (cabem em 43 colunas por construcao), a thread `victory-texback`, o ganho de qualquer uma.
