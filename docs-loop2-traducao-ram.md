# Loop 2: traducao Xbox -> Windows, RAM, wave64 e GPU (analise SO DE LEITURA)

Nenhum codigo foi editado, o jogo nao foi aberto, nada foi compilado ou executado. Fontes: `logs\ultimo.log` (28/11, 14:07-14:47, 65.524 linhas,
452 linhas de "fps", cena pesada de ~14:34 a 14:47), `logs\anterior.log` (so a partida/carregamento), `logs\config.txt`, `logs\aquecimento.log`,
`%LOCALAPPDATA%\VIctory\{cache-pareto,perfil}`, os `docs-*.md` e o codigo em `crates\`. Caminhos relativos a `freakshow\`.

Legenda de confianca em todo o documento:
- **[MEDIDO]** numero lido do log/arquivos desta maquina (media das ~190 linhas de cena pesada, 14:34-14:47, salvo dito).
- **[CODIGO]** fato lido no codigo (arquivo:linha), sem numero de desempenho.
- **[HIPOTESE]** estimativa minha. Nao foi medida; trate como palpite a validar.

---------------------------------------------------------------------------------------------------------------------------------------

## 0. Resumo honesto (leia isto primeiro)

1. **"Traduzir os arquivos do Xbox para Windows" nao ataca o gargalo.** O jogo e o `.exe` x86-64 do console rodando de verdade (`docs/architecture.md`);
   o que custa por quadro nao e formato de arquivo, e **emular a memoria unificada do console num PC com GPU separada** (espelhar a memoria do titulo
   na placa, vigiar escritas com `VirtualProtect`, subir o que mudou, trazer de volta o que shaders escreveram) mais **traduzir ~29 mil chamadas de lista de
   comandos por quadro**. Isso acontece em tempo de execucao, com dados que so existem enquanto o jogo roda; nao ha arquivo para converter antes.
2. **O que da para converter offline ja esta feito:** shaders (20.134 traducoes = 686 MB em `cache-pareto\shaders`), pipelines (biblioteca de 320 MB,
   88.620 conhecidos, 3.456 aquecidos) e o aquecimento (`victory warm`). O resto (texturas, audio, video) custa pouco CPU por quadro ou nao cabe em disco (secao 2).
3. **Onde esta o tempo [MEDIDO]:** 85 ms/quadro (12 fps). CPU: 370 ms de usuario + 62 ms de kernel POR QUADRO somados nas threads = ~5,1 dos 6 nucleos.
   Dessa CPU, **230 ms (53%) e o tradutor de lista `list::thin`** (29.000 chamadas a ~7,9 us cada). GPU: o cartao fica ~69% ocupado (~58 ms/quadro): GPU e CPU
   estao **ambas** perto do limite; cortar so uma nao passa de ~17 fps (GPU) ou ~25 fps (CPU) [HIPOTESE de teto, conta na secao 5].
4. **A RAM [MEDIDO]:** COMMIT privado 19,1 GB (16,1 GB residentes). Antes do mundo (menu) eram 7,0 GB. O maior bloco e **7,8 GB de memoria write-combined
   (buffers compartilhados com a placa)**, depois 3,8 GB de heaps do processo e 3,0 GB de heaps do titulo. O risco real nao e a RAM (7 GB livres) e sim
   **o limite de commit: sobraram so 0,5-1,8 GB** (RAM + arquivo de paginacao). Ver secao 3.
5. **wave64 -> wave32 NAO e um gargalo de velocidade.** So 6 shaders de compute nao traduzem (3 deles sao descartados ~1x/quadro). Os comentarios do codigo
   dizem que suporta-los **custaria** GPU (agua ~15 ms/quadro, defrag de decals 5,6-11,9 ms), nao economizaria (secao 4).
6. **Ganho realista com tudo que e viavel:** CPU -15% a -35%, GPU -10% a -25%, RAM commit -2 a -5 GB [HIPOTESE, soma dos projetos 1-8 abaixo]; ou seja,
   de 12 fps para algo como 15-20 fps. 30 fps estavel NAO e alcancavel so com otimizacao de traducao neste i5-9400F (6c/6t). Digo isso para nao prometer o impossivel.

---------------------------------------------------------------------------------------------------------------------------------------

## 1. O que e traduzido/convertido HOJE em tempo de execucao, e quanto custa por quadro

Atribuicao parcial da CPU [MEDIDO, somas por thread nao se somam ao total; o resto e codigo do titulo, driver e SO]:

| Parte | Custo por quadro [MEDIDO] | Onde (arquivo:linha) |
|---|---|---|
| Tradutor de chamadas de lista (`thin`) | 230 ms de CPU (todas as threads), 29.000 chamadas, ~7,9 us cada (ultimo bloco: 32.157 em 239 ms = 7,4 us) | `crates/victory-gpu/src/list/thin.rs:1-35`, `list.rs:163` (`with_state`, Mutex por chamada) |
| "Copiando de volta" (`copying back`, o que shaders escreveram -> memoria do titulo) | 42 ms/quadro na linha de fps (10 MB); a thread do relay passa 67 ms "landing" por quadro; 17 voos por quadro | `land.rs:1-50`, `host.rs` relay, `safecopy.rs` |
| Passe sobre o heap de views (slots, spans, texturas) | 10,3 + 3,3 + 10,9 = ~24 ms | `descriptor/host.rs`, `host.rs` ("the pass over the heap's views") |
| Passos das listas na thread de submissao ("preparing") | 54 ms avg (copias 18 ms / 37 MB; steps 23 ms; sob voos 9,9 ms; write-watch 6,9 ms) | `host/card_steps.rs`, `host.rs`, `watch.rs` |
| Refresh de texturas (ler, hash, detile) | 10,7 ms (todas as threads); texturas "0,7-2,2 ms / 30 MB" na linha de fps | `texture.rs:1535` (`Staging::detile`), `victory-formats/src/texture.rs:698/727` |
| Vigia de escrita (guards/VirtualProtect) | 5,8 ms perguntando + 3,8 ms trocando protecao + ate 34,8 ms esperando travas de guards (amostra) | `watch.rs:1-30,1905`, `titlewrite.rs` |
| Upload de constantes (fills) | 5.906 fills/quadro feitos na placa (2.384 KB); 10.631 CBVs "not in place" (PORT_CBV nao engata, ver 1.6) | `host/card_steps.rs`, `port_cbv.rs` |

### 1.1 Shaders (GCN/RDNA wave64 -> DXIL), pipeline de traducao
- Entrada: container do titulo com codigo nativo GFX10 (RDNA2). `victory-shader`: `native_programs` -> `spill::build` -> `ir::build` (SSA) -> `structure::structure`
  (remove EXEC: mascara de lane vira booleano por lane) -> `resource::track` (descritores) -> `io::raise` -> `emit` (bitcode DXIL proprio, SM 6.6, **sem DXC**)
  -> passes de limpeza -> o driver compila o DXIL na criacao do PSO. Entrada em `crates/victory-shader/src/emit/mod.rs:487` (`translate`), `:496` (`translate_plain`), `:525` (`emit`).
- Limpeza propria: `emit/bitcode/opt.rs:1-45` (DEAD, FOLD, REUSE, FACTS, LOADS; todas exatas; `VICTORY_SHADER_OPT`, padrao = todas, `emit/mod.rs:400`). Faltam passes
  mais fortes (ver projeto 7).
- Cache: `shader_cache.rs:32` (`use_shader_cache`), chave em `:50` (`build()`: BLAKE3 das **fontes do tradutor** + variaveis; qualquer edicao em `victory-shader`
  invalida TODAS as traducoes, salvo `VICTORY_SHADER_KEY=version`, `:26` e `:62-67`). Entrada por container em `:163` (`host_shader`), pre-traducao em lote em `:153` (`precompile`).
- Pasta: `%LOCALAPPDATA%\VIctory\cache-pareto\shaders` = **20.134 arquivos, 686 MB** [MEDIDO]. Na partida a RAM guarda 19.106 containers (189 MB) e
  3.401 traducoes (106 MB) [MEDIDO, `copystat: memory kept beside`]; ou seja, so ~3,4 mil shaders sao de fato usados na cena.
- Pipelines: biblioteca de pipelines do host (`pipeline/library.rs:1-30`, arquivo mapeado, **320 MB**, `host-pipelines.bin`), livro de pipelines (`pipeline/known.rs:40`, `VICTORY_PIPELINE_BOOK=1`):
  **88.620 conhecidos, 3.456 aquecidos** (`warm-done`), 3.467 "early" [MEDIDO, `aquecimento.log` 14:01-14:07]. O aquecimento `--used` fez 2.547 pipelines em 364 s (mediana 135 ms,
  p90 1,4 s, p99 5,3 s, maximo 19 s) [MEDIDO].
- "shader does not translate; its pipelines' draws are dropped" (`pipeline.rs:184`): **6 shaders de compute** em 28/11, todos com
  "no wave32 lowering for this wave64 program" [MEDIDO]: `02384a60fda6f2d0`, `5dc3b25986622949`, `6f225b641c5b0708` (descartados ~1/quadro cada), mais `6b82bc7d22016cb5`, `926c46bab3b86bd6`, `a10179ab7eda0dc3` (nao usados na cena).
- Draws descartados [MEDIDO, linha de fps]: ~88-101 por quadro "sem pipeline do host" + **~450 indirect/quadro**. Os motivos listados: 85,6/quadro "estagio do construtor de estrutura de ray tracing, desligado";
  ~3 de compute que nao traduzem; e **449/quadro "being made"**. Esses 449 **nao** sao pipelines pendentes (a fila fica em 0): `missing()` (`pipeline/make.rs:213-218`) responde "being made"
  para todo pipeline cuja `made` nunca foi preenchida, e `ready()` (`make.rs:304`) devolve `None` sem criar quando `p.left_out` esta definido. Ou seja: sao os ~1.000 `CS_RaytracingResolve`
  deixados de fora de proposito sem BVH (`make.rs:91-130`, `VICTORY_RT_RESOLVE=0` por padrao). [CODIGO + MEDIDO; a ligacao "449 = left_out" e inferencia minha, a verificar acrescentando `left_out` ao texto de `missing()`].
- **Achado aberto:** os metodos de dispositivo `0x1c8` e `0x218` (criacao de pipeline que o titulo chama) **nao sao implementados** (`device.rs:349-396`, tabela `:452/:455`): o log registra >=16.384 chamadas de `0x1c8`
  e >=2.048 de `0x218`, todas falhando "the title goes without this pipeline" [MEDIDO, o log so imprime em potencias de 2]. O comentario diz que o titulo "segue sem esse pipeline, em silencio". Nao se sabe se isso e
  inofensivo (o titulo cai para outro caminho) ou e a causa de efeitos que faltam na imagem [HIPOTESE aberta]. Os dois ponteiros-descricao ja sao registrados no log; decifrar o formato vale um projeto proprio (projeto 9).

### 1.2 Texturas (detile/swizzle, formatos, BC7, mips, "refreshes", "copying back")
- Os dados do titulo ja estao em **BC1-BC7 (blocos comprimidos)** no layout tiled do RDNA2 (`victory-formats/src/texture.rs:1-40`, algoritmo do addrlib). A placa NVIDIA aceita BC1-7 nativos:
  **nao ha conversao de formato**, so destile (CPU, `walk::<true>` em `texture.rs:727`, copia por corridas `copy_run`) para um buffer de staging e `CopyTextureRegion` (`texture.rs:1-14`, `:1535`).
- BC7/BCPack: o decodificador BCPack (`victory-formats/src/bcpack.rs`, tabelas de 78 KB, unica excecao da politica de assets) roda nas threads do DirectStorage emulado ao carregar, **nao** por quadro. `VICTORY_BC7_ROTATION=1` (`bcpack.rs:748`) so escolhe a leitura do bit de rotacao.
- Mips: o titulo guarda toda a cadeia em memoria e so mantem alguns niveis; `tiles.rs` ("levels on demand", `VICTORY_LEVELS_ON_DEMAND=0`, desligado) pouparia VRAM com `CreateReservedResource`; `resource.rs` `held_only` limita o primeiro nivel lido.
- Custo por quadro [MEDIDO]: refresh 7-10 ms de CPU; upload 22-30 MB/quadro; 475 de 476 uploads "left out" (a copia ja tinha os bytes); watch: 7.590 MB checados, **7.559 MB inalterados (99,6%)** -> a vigia confere muito e quase nada mudou.
  Streaming: 132.857 texturas "picked by index" enviadas (10,7 GB) desde o inicio; 60.208 copias do host soltas (4,66 GB) e 5.206 refeitas.
- "copying back" nao e textura: e o retorno ao titulo do que shaders escreveram em buffers (secao 1.6).

### 1.3 Vertex/index/constant buffers
- Buffers do titulo vivem na memoria do titulo (endereco do console). O host precisa de uma copia visivel na placa: "card copies" (`shadow.rs:222-240`, `VICTORY_CARD_BUFFERS_MB=1536` no `config.txt`)
  ou janelas ("windows outside buffers", `shadow.rs`), mantidas coerentes por vigia + merge (`land.rs`, `safecopy.rs`). Constantes: `PORT_CBV` (`port_cbv.rs`) leria in-place, mas depende de `VICTORY_PORT_CONSTANTS=1`.
- Custo [MEDIDO]: 22 MB/quadro subindo em 88.378 faixas, 12.122 pedacos comparados na placa, 259 buscados de volta (16 MB, 5,8 esperas = 9 ms); 4.200 copias de titulo/quadro; 5.906 fills/quadro.
- Vertex fetch: o titulo busca vertices no proprio shader (tbuffer_load); o tradutor le bytes crus e converte (`emit/mod.rs:23-33`). Nao ha conversao de formato de vertice por CPU.

### 1.4 Mesh shaders
- Programas `ms_6_6` traduzidos como pipelines de mesh (`emit/mod.rs:46-56`); `DispatchMesh(x,1,1)`. Placa NVIDIA suporta. [MEDIDO] `indirect mesh dispatches: maior grupo 2727, 32.350 grupos pedidos/quadro`.
  Rectangle lists viram triangulos via geometry shader proprio (`emit/mod.rs:57-64`, `rect.rs`).
- Do run de medicao de GPU (27/11, exe antigo, modo `MEDIR=gpu`): `mesh` = 9% do tempo de GPU, `indirect` 14%, `dispatch` (compute) **~75%**, draw/indexed ~0,5% (secao 5).

### 1.5 Video e audio
- Video: `Bink2Scarlett.dll` e a DLL do proprio titulo (codigo nativo; o decode usa compute shaders que passam pelo tradutor acima). `movies.rpf` = 8,8 GB. Nada especifico do emulador. Sem medicao de custo [sem dado].
- Audio XMA: decodificador proprio em Rust (`victory-formats/src/xma.rs`, baseado em wmaprodec do FFmpeg) chamado por `victory-hle/src/modules/audio.rs:688-700` (thread que acorda a cada 2 ms, 500 acordadas/s). Custo nao aparece no log [sem dado]; `audio.rpf` = 28,5 GB.
- DirectStorage emulado (`dstorage.rs:632-659`): workers = numero de processadores (6!), prioridade normal, lendo/inflando zlib/BCPack de `levels.rpf` (76 GB) etc. Concorre com as 5 threads de gravacao do titulo
  durante o streaming [CODIGO]; nao ha contador de CPU por worker no log [sem dado].

### 1.6 Coisas ligadas que nao fazem o que parecem [MEDIDO]
- `VICTORY_PORT_CBV=1` esta ligado em `config.txt`, mas a linha do log diz **0 tabelas lidas in-place, 10.631 "not in place"** por quadro. Ele so engata com `VICTORY_PORT_CONSTANTS=1`, que a skill (`.claude/skills/victory-port/SKILL.md:67`)
  registra como desligado porque piorou a GPU (RAM do PC via PCIe). Alem disso a chave entra na chave do cache de shaders (`shader_cache.rs:~126`). Recomendo desligar `PORT_CBV` enquanto `PORT_CONSTANTS=0`.
- `VICTORY_EARLY_DEPTH=0` (desligado por causa de vidro/neblina, `emit/mod.rs:188-200`), `VICTORY_INPLACE=0`, `VICTORY_COPY_BESIDE=0`, `VICTORY_STORE_BESIDE=0`, `VICTORY_ROOT_BIND_CACHE` ausente (padrao desligado, `draw.rs:565`).

---------------------------------------------------------------------------------------------------------------------------------------

## 2. O que da para converter OFFLINE ou cachear de forma persistente

Regra de politica (`docs/asset-policy.md`): nada derivado do jogo vai para o repositorio; `victory_core::ensure_outside_repo` ja barra gravacao de derivados na pasta do codigo. Qualquer cache novo
deve ficar sob `VICTORY_CACHE_DIR` (`%LOCALAPPDATA%\VIctory\cache-pareto`), so neste PC, e nunca em `freakshow\`. Disco: ~419 GB livres [MEDIDO]; caches atuais: `cache-pareto` 1,4 GB + `cache-belobug` 0,6 GB + `cache` 0,44 GB (os dois ultimos sao de versoes antigas e
podem ser apagados pelo usuario para recuperar ~1 GB; nao fiz nada).

| Item | Ja existe? | Ganho esperado | Disco | Risco |
|---|---|---|---|---|
| Pre-traducao de TODOS os shaders do jogo | **Sim**: `victory shaders` (`apps/victory/src/main.rs:102`) varre arquivos por "DXBC"/SGD5 (`shader.rs:42-60`); o livro conhece os que o jogo cria de fato | CPU: tira traducoes do meio do jogo; hoje so 3,4 mil de 19,1 mil containers sao usados na cena. Ja resolvido para os usados (mediana de traducao irrelevante em regime). [MEDIDO: cache completo] | 686 MB hoje; todo o conjunto ~1 GB [HIPOTESE] | nenhum de imagem |
| Pre-geracao de pipelines (`victory warm`) | **Sim**, mas so `--used` (3.456 de 88.620) | Reduz engasgos ao criar PSO na 1a vez. 88.620 pipelines inteiros = ~3,5 h de CPU (2.547 em 364 s -> ~7/s; extrapolacao linear, [HIPOTESE]) e biblioteca de ~8 GB (320 MB / 3.456 = ~92 KB por pipeline x 88.620) [HIPOTESE, extrapolacao linear] | ~8 GB [HIPOTESE] | biblioteca e invalidada por driver NVIDIA novo ou qualquer mudanca do tradutor |
| Cache de texturas ja destiladas (formato Windows) | **Nao** | **Pequeno em regime**: refresh+detile = 7-10 ms de CPU de ~430 (~2%). So ajuda no streaming. Texturas so existem em memoria do titulo (o titulo as escreve via DirectStorage); a chave de cache teria de ser (arquivo, offset, tamanho) do pedido DStorage, nao a textura | 10,7 GB ja enviados em 13 min; o mundo todo seria dezenas/centenas de GB [HIPOTESE] | alto: coerencia com o titulo que reescreve texturas; nao recomendo |
| Cache de descompressao do DirectStorage (zlib/BCPack -> bytes finais) | **Nao** | So reduz CPU dos workers durante streaming; sem medicao de quanto (nao ha contador). Poderia ser um cache LRU por (arquivo, offset, len, modo) em `dstorage.rs` | `levels.rpf` 76 GB comprimido; descompresso e varias vezes maior: **nao cabe inteiro** em 419 GB [HIPOTESE]; LRU de ~100 GB possivel | medio; precisa invalidar por mtime/tamanho do arquivo |
| Audio XMA -> PCM offline | **Nao** | CPU: pequeno (um nucleo parcial) [HIPOTESE]. 28,5 GB de XMA vira ~10x em PCM | inviavel em disco | baixo, mas desproporcional |
| Video (Bink2) | n/a: DLL do titulo | nenhum |  | |

Conclusao da secao 2: **o unico "pre-processamento" com retorno claro ja foi feito (shaders e pipelines usados).** O que falta e (a) ampliar o aquecimento (`warm` sem `--used`, projeto 6) para eliminar
engasgos de 1a criacao e (b) um cache de decodificacao do DirectStorage (projeto 10), com ganho so no carregamento.

---------------------------------------------------------------------------------------------------------------------------------------

## 3. Mapa da RAM (COMMIT 18,7-19,1 GiB)

Fonte: `copystat: memory map (219201 regions)` e `memory: 19139 MB private` de 14:47:00-09 [MEDIDO]. "Resid." = em memoria fisica agora.

| Regiao | Commit | Resid. | O que e | Onde (codigo) |
|---|---|---|---|---|
| Buffers write-combined (compartilhados com a placa) | **7.788 MB** | 1.593 MB | 66 blocos de 64 MB (4.200 MB) + 76 de 32 MB (2.152 MB) + 256/174/128 MB... = heaps de upload/shared/readback do D3D12 (buffers de upload, staging, janelas). Acumulado: 45.178 buffers de upload (27 GB) e 46.775 shared (11,4 GB) criados desde o inicio | `shadow.rs`, `pool.rs`, `upload.rs`, `host.rs` `shared_buffer` |
| Heaps do processo (15,8 MB cada) | 3.827 MB | 3.160 MB | alocacoes do Rust e do driver: 1.523 listas de host vivas (scratch 149 MB, 51 MB sobrando), 8.112 views distintas (472 MB), tradutor, traducoes (106 MB), containers (189 MB) | `list.rs:281` |
| Heaps do titulo (privados, enderecos do console) | 3.055 MB | 1.715 MB | memoria do proprio jogo (CPU) | titulo |
| Janelas de memoria do titulo + alocacoes de 4 MiB | 1.685 MB | 1.559 MB | "host copies of title memory": 4.190 vivas = 2.860 MB, das quais 500 janelas fora de buffers = 2.076 MB sobre 1.956 MB de memoria do titulo (copias da propria memoria do jogo) | `shadow.rs:490` (`VICTORY_CARD_WINDOWS_MB`), `host.rs:386` (`keep_freed`) |
| Outras alocacoes privadas >= 1 MB | 2.559 MB | 2.207 MB | 30 de 32 MB (927 MB), 37 de 8 MB, etc. | n/d |
| Views das paginas do titulo (mapeadas, nao privadas) | 4.063 MB | 2.600 MB | secoes do xmem | `victory-hle/src/modules/xmem.rs` |
| Pool de paginas do titulo (mapeado, >= 1 GB) | 3.977 MB | **0 MB** | commit sem RAM fisica (reservado e nunca tocado) | `xmem.rs` |
| Arquivos e mapeamentos | 4.998 MB | 3.273 MB | inclui biblioteca de pipelines (297 MB mapeada), caches, DStorage | `pipeline/library.rs` |
| Programas e bibliotecas | 498 MB | 247 MB | | |

Outros pontos [MEDIDO]:
- Menu/pausa (14:08-14:28): privado 7,0 GB, residente 3,7 GB. No mundo: 19,1 GB e 16,1 GB. O mundo "custa" 12 GB de commit.
- Placa: **VRAM 6.228 MB de 7.044 MB e 4.806 MB da memoria do PC em uso pela placa** (compartilhada). Com 8 GB a placa ja estoura para a RAM: shaders que acessam buffers no lado da RAM atravessam o PCIe (`shadow.rs:226-229`).
- Texturas: 14.865 copias do host vivas = 2.821 MB; blocos do pool de texturas 3.392 MB + 320 MB de staging; 725 copias "que o host renderiza" 1.269 MB; 13.974 "que o titulo preenche" 1.548 MB; "1.844 MB de blocos livres".
- Pressao: 14:29:37 `host memory pressure: limiting texture prefetch`, commit disponivel 3.971 MiB (`residency.rs`). Em 14:30:45 sobraram **650 MB de commit**; nos 13 min seguintes 540-1.860 MB. Um estouro = `E_OUTOFMEMORY`/queda.

Onde reduzir sem perder qualidade [HIPOTESE, nenhum medido]:
1. **Nao e preciso mexer em copia de textura em RAM:** o emulador ja nao guarda copia em RAM de textura residente (so staging, 58 MB vivos de 151 e 320 MB no pool). A "textura em RAM" de verdade e a memoria do titulo (tiled), que ele mesmo gerencia e nao pode ser solta.
2. **Folga de commit de graca (so configuracao do Windows, decisao do usuario):** aumentar o arquivo de paginacao (ex.: 24-32 GB). Nao muda desempenho, so evita o teto de commit (0,5-1,8 GB de folga). Eu nao mexi.
3. **Buffers write-combined (7,8 GB):** e o maior alvo. Chaves que ja existem: `VICTORY_CARD_BUFFERS_MB` (config 1536; `shadow.rs:228`), `VICTORY_MEMORY_CARD_MB` (4096; `shadow.rs:5742`),
   `VICTORY_KEEP_FREED=0` (`host.rs:386`: hoje mantem janelas e staging por 5 min com 12 GiB livres e 1 GiB de scratch), `VICTORY_SWEEP`, `VICTORY_CARD_WINDOWS_MB`, `VICTORY_DSTORAGE_STAGING_MB` (`dstorage.rs:236`),
   `VICTORY_KEEP_SNAPSHOTS` (padrao off; o comentario `shadow.rs:2989` diz que 768 MB estourou a RAM em 27 s). Falta **etiquetar cada alocacao write-combined por sitio de chamada** para saber quanto de 7,8 GB e staging, upload de texturas, upload de lista, janelas (projeto 2).
4. **`VICTORY_INPLACE=1` + `VICTORY_INPLACE_MB=2048`** (`inplace.rs:86-97`): a placa le a memoria do titulo no lugar; some a copia do host (janelas 2,0 GB) e o trafego de subida/merge. Risco: o titulo nao pode decommit/protect enquanto a janela esta aberta, e leitura via PCIe pode piorar a GPU (mesmo efeito visto no PORT_1). Nunca testado neste PC (`docs-alvos-cpu.md` 1.3).
5. **Paginas de 64 KiB vs 4 KiB:** a vigia trabalha em blocos de 64 KiB (`watch.rs`, `land.rs:BLOCK`) e a coerencia em 4 KiB (`PAGE`); `VICTORY_POOL_SMALL=1` (config; `pool.rs:505`) coloca texturas pequenas em multiplos de 4 KiB para economizar ate 60 KiB/textura de VRAM, ao custo de ja ter causado page fault do autor do fork. Nao e uma alavanca de RAM, e de VRAM.
6. `VICTORY_VIEW_LIMIT`/heap de views: o heap de views da NVIDIA e limitado a 1.000.000 (`descriptor/host.rs:1636`); o jogo usa 1.245.184: **245 mil slots leem um slot nulo** [MEDIDO, WARN em 14:07:42]. Nao e RAM, mas explica texturas/buffers "faltando" sem erro. Passaria para o limite maior se a placa aceitar `1<<21` (`:1642`), mas a NVIDIA travou la (`:1665-1670`).

Chaves `VICTORY_*` com efeito em memoria (de `config.txt`, padrao entre parenteses quando conhecido): `TEXTURE_ROOM_PERCENT=95` (padrao 90, `resource.rs:1831`), `CARD_BUFFERS_MB=1536`, `CARD_BUFFERS_MIN_KB=1024`, `CARD_ROOM_FOR_TARGETS_MB=1800`, `POOL_SMALL=1`, `PICKED_MB` (32, `picked.rs:76`),
`TEXTURE_BUDGET_MB`, `TEXTURE_KEEP`, `TEXTURE_SWEEP`, `TEXTURE_POOL` (liga blocos), `VRAM_BUDGET_MB` (`host.rs:859`), `MEMORY_CARD_MB`, `KEEP_FREED`, `SWEEP`, `INPLACE`/`INPLACE_MB`, `KEEP_SNAPSHOTS(_MB)`, `DSTORAGE_STAGING_MB`, `LIST_POOL` (`list.rs:281`),
`SCRATCH_POOL` (`host.rs:1938`), `SNAPSHOT_POOL` (`shadow.rs:1358`), `ROOT_VIEW_MB`/`ROOT_UAV_MB` (`draw.rs:993/2088`), `KEEP_VIEWS` (`descriptor/host.rs:4905`).

---------------------------------------------------------------------------------------------------------------------------------------

## 4. wave64 na GPU NVIDIA (wave32): "no wave32 lowering for this wave64 program"

Como funciona [CODIGO]:
- O console executa wave64. O host reporta `min=32 max=32` (`host wave lanes`, log). `emit()` (`emit/mod.rs:525`) tenta primeiro traduzir como esta (`emit_program`, que devolve o tamanho de wave que o programa exige).
  Se o programa de **compute** e wave64 e ainda precisa de 64 lanes (`stuck`, `:541-548`), tenta formas, nesta ordem (`:560-731`): sem saidas antecipadas; sem "skips"; cada meia-wave como wave propria
  (`with_local_waves`, exato se for o "idioma de alocacao"; senao aproximado); "wave-wide" (`widen`, `:785-879`: dois group barriers por desvio, so quando o grupo tem exatamente 64 threads, ou seja 1 wave do console).
- Se tudo falha e o resultado ainda exige wave 64, `supported()` (`:751-760`) devolve o erro que aparece no log. Depois uma ultima tentativa com `threading::constant_edges` (`:767-775`).
- O que bloqueia: troca de mascara de lane onde nem toda lane roda (`DIVERGENT_MASK_EXCHANGE`, `lower.rs:454`, `:3601`, `:4333`), `LANE_MASK`, `MASK_ELSEWHERE`, shared memory lida/escrita onde nem toda lane roda, e grupos de varias waves do console (`widen` recusa: `:792-807`).
  O historico no codigo: "WAVE_WIDE" liga barreiras dentro de desvios e **derrubou a placa** nas corridas 121-124 (`:629-633`), por isso so fica ligado para 2 kernels (digests em `:637-642`) ou com `VICTORY_WAVE_WIDE=1`.
  Barreira que um thread do grupo nunca alcanca trava a NVIDIA ate o Windows resetar a placa (`:252-259`).
- Depuracao: `VICTORY_WAVE_WHY=1` imprime cada tentativa e a razao (`:550`); `victory translate --list` mostra por shader. `VICTORY_HOST_WAVE` (`apps/victory ... translate.rs`) simula o host no lote offline.

Ganho de suportar mais shaders [HIPOTESE + comentarios do codigo]:
- Imagem: ganha-se efeitos que hoje somem. Os 3 descartados por quadro sao o **defrag de decals** (`02384a60fda6f2d0`) e a **luz da agua em tiles** (`5dc3b25986622949`, `6f225b641c5b0708`) (`pipeline/make.rs:57-90`).
- Velocidade: **piora**. Os comentarios do codigo medem na forma wave-wide: agua "~15 ms de GPU por quadro e deixa tiles escuros" (`make.rs:60-64`, VIctory-NVIDIA 35c1560); defrag "5,6-11,9 ms" (`make.rs:77-80`); `VICTORY_WATER_SKIP=1` e `VICTORY_LEAVE_OUT=...` existem justamente para pular esses shaders. Portanto, hoje a falha de traducao
  esta "economizando" ~20-27 ms de GPU/quadro em relacao a traduzi-los, as custas da imagem (agua e decals). Se alguem quiser fidelidade, a chave a mexer e a traducao (`VICTORY_WAVE_WIDE`, `VICTORY_WAVE_LOCAL`, `VICTORY_WAVE_OWN_BITS`); para velocidade, o certo e **nao** investir aqui. Os outros 3 shaders nao aparecem na cena medida.
- Medicao de impacto potencial (sem custo): `victory translate --list` sobre o lote de shaders para contar quantos programas CS wave64 caem em cada razao; o log so lista 6 hashes, o que sugere cobertura alta (o ultimo log nao tem contagem total de programas wave64 que traduziram) [sem dado].

---------------------------------------------------------------------------------------------------------------------------------------

## 5. Por que a GPU gasta ~58-68 ms com ~3,5-3,9 mil draws

Medido hoje [MEDIDO, 14:34-14:47]: 69% de ocupacao da placa (media; min 3, max 90) em quadros de 85 ms => ~58 ms de placa/quadro (o painel F3 do usuario mostrou 68 ms); 3.482 draws/quadro; 17 submissoes/quadro; 32.350 grupos de mesh indirect/quadro;
**849 esperas "por todas as escritas de shader anteriores" (grupos de barreira do titulo) + 178 comandos indirect limitados** por quadro (`copystat.rs:1350`); VRAM 6,2/7,0 GB com 4,8 GB da RAM em uso pela placa; resolucao interna 0,667 (`VICTORY_RENDER_SCALE=0.667`, `config.txt`).
Observacao: o campo "on the GPU" da linha de fps (~3 ms) e espera da thread de submissao, **nao** tempo de GPU.

Medicao de GPU por comando (corrida de 27/11, `perfil\gpu-timing-resumo.txt`, exe antigo `victory-3d-rtx-pareto-residency.exe`, modo `MEDIR=gpu` que ja serializa e infla o tempo; 114 blocos; media dos ultimos 60: 183 ms/quadro) [MEDIDO, com ressalva de ser outra versao/cena]:
- `dispatch` (compute) 136 ms = **74%**; `indirect` 27 ms = 15%; `mesh` 18 ms = 10%; draw/indexed/copy/texture < 1%.
- Os 4 compute mais caros somam ~83 ms (hashes `8cbd7f5b9ce7530c` 22 ms, `8b437ab61d8008fe` 21 ms, `47d8c225abfcb246` 20 ms, `528278df1274cb33` 19 ms), 1 despacho cada; seguem `17af85f170e66f30` 9 ms, `f46117391dd81461`, `f7fc6c984427fef3`, `32aa8384586e0f12`, `477b52e73ddeb6f2` ~6 ms.
  (Estes nao sao os mesmos 6 shaders que nao traduzem hoje.) A conclusao robusta: **o custo de GPU e compute pesado, nao a quantidade de draws.** Ordem de grandeza coerente com os 58 ms de hoje, mas **repetir `MEDIR=gpu` com o exe atual** antes de agir (projeto 1).

Candidatos, do mais provavel ao menos [todos HIPOTESE, salvo onde marcado]:
1. **Shaders de compute caros traduzidos sem otimizador forte:** o DXIL e gerado por `lower.rs` (13.611 linhas) calculando "cada dword de cada registro que a instrucao escreve" (`opt.rs:7-9`); so 5 passes exatos de limpeza; o driver NVIDIA recompila, mas o EXEC emulado como mascara por lane (`structure.rs`) deixa desvios e guardas que o driver nem sempre elimina.
   O proprio comentario de `emit/mod.rs:325-329` mediu em AMD que varias trocas micro dao ~0; ganho real exigiria passes maiores (hoisting, CSE entre blocos, fusao de carga de 4 dwords: `raw_dwords`, hoje so em AMD).
2. **Barreiras/UAV:** 849 esperas globais por quadro. O proprio codigo tem os instrumentos: `VICTORY_BARRIER_TEST=groups|indirect|both` (`copystat.rs:260-280`, "so para medir tempo": remove as esperas), `VICTORY_UAV_DEDUP=1` (`loop2.rs:4-7`: elimina espera que repete a anterior), `VICTORY_BARRIER_LOG=1` (lista formas). **Nunca medidos neste PC** [sem dado]. Se uma barreira UAV global custar ~20-50 us de drenagem, 849 = 17-42 ms (so se estiverem no caminho critico) [HIPOTESE de ordem de grandeza].
3. **Buffers do titulo no lado da RAM:** 4,8 GB da memoria do PC em uso pela placa; cada leitura/escrita/atomica de shader nesses buffers atravessa o PCIe (`shadow.rs:226-229`). A nota do usuario ja relata que PORT_1 (in-place) piorou a GPU, consistente com isso [MEDIDO pelo usuario em teste anterior, `SKILL.md:67`].
4. **Mesh/indirect:** 32 mil grupos de mesh/quadro e ~4,4 mil comandos indirect (no run antigo `indirect` 4.404 comandos = 27 ms). Cada comando indirect tem passes de "limite" de nossa autoria (178/quadro, `indirect.rs`).
5. **Resolucao interna 0,667 e pos-processamento:** ja reduzida. Descer para 0.58/0.5 (`menu`/`VICTORY_RENDER_SCALE`) corta pixel shader mas nao compute fixo de tela cheia. 0.5 foi relatado pelo autor como derrubando sem `OWN_UPSCALER` (`docs-rodada7.md` secao 2).
6. **Overdraw/depth tardio:** `VICTORY_EARLY_DEPTH=0` (`emit/mod.rs:188-200`): shaders de pixel que escrevem em UAV/descartam testam profundidade DEPOIS; ligado teria early-z. Desligado por defeito do vidro (as escritas atomicas do passe transparente) e porque invalida o cache (retraducao de pixel shaders). Draw/indexed somam < 1% da GPU no run antigo, entao o ganho aqui deve ser pequeno [HIPOTESE fundamentada].
7. **Precisao half:** o console usa f16 empacotado (`VICTORY_F16_NEAREST` entra na chave de cache, `shader_cache.rs:~93`); a RTX 5060 Ti executa FP16 com a mesma taxa do FP32 em ALU geral (sem ganho 2x como em RDNA) [CODIGO + conhecimento geral]. Baixa prioridade.
8. **Cache de PSO:** ja existe e funciona (biblioteca 320 MB); nao reduz GPU, so engasgos.

Teto de FPS (conta simples, [HIPOTESE]): se a CPU/critical-path caisse para 0, a GPU de ~58 ms limita a ~17 fps; se a GPU caisse para 0, os ~85 ms de CPU/critical-path limitam a ~12 fps. Para chegar a 20 fps (50 ms) os DOIS lados tem que cair ~40%.

---------------------------------------------------------------------------------------------------------------------------------------

## 6. Ranking de projetos (ganho/risco), cada um atras de variavel

Esforco em linhas aproximadas. Ganho: M = medido, H = hipotese. Todos entram desligados e A/B pela linha de fps/`ms/frame` na mesma cena (regra de ouro 6 da skill).

| # | Projeto | Esforco | Ganho esperado | Risco | Ativacao |
|---|---|---|---|---|---|
| 1 | **Rodada de medicao com as chaves ja prontas (zero codigo)**: `MEDIR=gpu` (tempo por comando), `MEDIR=cpu` (perfil), `VICTORY_THIN_OPS=1` (tempo por tipo de chamada de lista, `loop2.rs`), `VICTORY_BARRIER_LOG=1`, `VICTORY_BARRIER_TEST=groups` (so cronometro, imagem pode errar), `VICTORY_WAVE_WHY=1`. Define quais dos projetos abaixo valem | 0 linhas; 1-2 sessoes de teste | nenhum por si (so informa); decide o resto | nenhum (modo de medicao deixa o jogo mais lento) | variaveis acima; `Play-Freak.cmd` `MEDIR=` |
| 2 | **Atribuicao de RAM por sitio de alocacao** (etiquetar os 7,8 GB write-combined: staging de textura, upload de lista, janelas, buffers de placa) e linha no log a cada 60 s | ~150-250 linhas em `host.rs`/`shadow.rs`/`pool.rs`/`copystat.rs` (so em build com copystat) | habilita corte de commit de 2-5 GB [H]; sem ele os cortes abaixo sao as cegas | baixo (so contadores) | `VICTORY_MEM_TAGS=1` |
| 3 | **Filtro de chamadas redundantes no fluxo `thin`**: nao traduzir `SetPipelineState`/`SetDescriptorTable`/`IASet*`/viewport/scissor/root-constants que repetem o estado ja gravado na lista. Passo zero: testar `VICTORY_ROOT_BIND_CACHE=1` (ja existe, `draw.rs:494,565`, desligado) e `VICTORY_UAV_DEDUP=1` (`loop2.rs`). Passo 1: estender o cache a pipeline/IA/viewport. Ataca os 230 ms (53% da CPU) | zero para o passo 0; ~300-500 linhas em `list/thin.rs`, `list.rs`, `draw.rs` | CPU -5% a -13% do total (10-25% do `thin`) [H]; GPU: algumas chamadas de driver a menos [H] | medio: estado em lista precisa invalidar apos bundles/`ExecuteIndirect`/passes proprios (`draw.rs:565-575` ja descreve a regra) | `VICTORY_ROOT_BIND_CACHE=1`, `VICTORY_UAV_DEDUP=1`; novo `VICTORY_STATE_DEDUP=1` |
| 4 | **Build otimizado do tradutor: PGO + `lto="fat"` + `target-cpu=skylake`** no perfil de jogar. `docs-alvos-cpu.md` 2.3: precisa `llvm-tools-preview` e uma coleta no jogo | so build (`tools\Build-Native.cmd`); 0 linhas Rust | CPU 5-15% do tradutor de listas = 3-8% do total [H, literatura] | baixo (so build); nativo nao roda sem AVX2 | `COMPILACAO=nativa|jogar` (ja existe), novo `COMPILACAO=pgo` |
| 5 | **Menos threads que nucleos**: o i5-9400F tem 6 nucleos e o emulador abre THIN=4 + UNDER=3 + VIEW=3 + PIPELINE_WORKERS=3 + WIDE + LAND + MAP + DStorage (6) + XMA + 5 threads do titulo, tudo em prioridade ALTA. Testar `THIN_THREADS=3`, `UNDER_THREADS=2`, `VIEW_THREADS=2`, `DSTORAGE_WORKERS=3`, `DSTORAGE_PRIORITY=-1` | 0 linhas (so variaveis, 1 por rodada) | CPU: reduz trocas de contexto; -0% a +10% de fps [H], pode piorar | baixo | `VICTORY_THIN_THREADS`, `VICTORY_UNDER_THREADS`, `VICTORY_VIEW_THREADS`, `VICTORY_DSTORAGE_WORKERS`, `VICTORY_DSTORAGE_PRIORITY` |
| 6 | **Aquecimento completo de pipelines em lote noturno** (`victory warm` sem `--used`, ja existe) + `known-shaders` completo; elimina compilacao de PSO durante o jogo | 0 linhas para rodar; ~40 linhas para limitar disco/tempo e pausar com o jogo aberto | engasgos de 1a criacao (mediana 135 ms, p99 5,3 s por pipeline [M]) somem; fps medio igual | baixo; ~3,5 h de CPU e ~8 GB de disco [H]; invalidado por driver/tradutor novo | `AQUECER=1` sem `--used` (hoje `warm --used`, `Play-Freak.cmd` ~l.536/612); `warm --limit N` |
| 7 | **Passes de otimizacao DXIL maiores** (CSE global, LICM de cargas de descritor, fusao de `bufferLoad`, descarte de guardas EXEC provadamente cheias, propagacao de constantes de loop). Alvo: os ~5-10 compute mais caros do item 5 (secao 5) | ~600-1.200 linhas em `emit/bitcode/opt.rs` + testes (`valu_tests`, `diff_tests` ja existem) | GPU -5% a -20% do tempo de compute [H, depende do perfil do projeto 1]; mexe na chave do cache (retraducao: ~minutos `victory shaders` + aquecimento) | medio-alto: um bug aqui altera imagem de forma silenciosa; ha infraestrutura de teste diferencial | estender `VICTORY_SHADER_OPT` (bits novos; ja faz parte da chave do cache, `emit/mod.rs:400`) |
| 8 | **Reduzir RAM do lado da placa**: `VICTORY_KEEP_FREED=0`, `VICTORY_CARD_BUFFERS_MB` menor, `VICTORY_MEMORY_CARD_MB`, e `INPLACE=1` nivel 1 com `INPLACE_MB=2048` (secao 3) + arquivo de paginacao maior (decisao do usuario, fora do codigo) | 0 linhas (variaveis); ~30 linhas se quiser um limite novo para janelas | commit -1 a -3 GB [H]; nao muda CPU; risco de piorar GPU (PCIe) | medio: INPLACE nunca testado aqui; `CARD_BUFFERS_MB` menor manda buffers para a RAM e piorou GPU em testes antigos | variaveis citadas |
| 9 | **Decifrar `0x1c8`/`0x218`** (metodos de criacao de pipeline nao implementados, >=16.384 + 2.048 chamadas): registrar a descricao completa (ja ha 16 palavras) e comparar com os pipelines que existem. Pode revelar pipelines que faltam (mesh/RT) | ~100-300 linhas em `device.rs:349-396` + analise | desconhecido: [H] de 0 (titulo cai em outro caminho) a efeitos que faltam na imagem; GPU +/- | medio: criar pipelines que o titulo hoje nao usa pode custar GPU | `VICTORY_UNKNOWN_PIPELINE_LOG=1` (novo) |
| 10 | **Cache persistente do DirectStorage** (arquivo, offset, tamanho, modo -> bytes decodificados), LRU de ~100 GB, so em `%LOCALAPPDATA%` | ~400-700 linhas em `dstorage.rs` (+ indice em disco) | CPU de carregamento/streaming (workers zlib/BCPack) cai; em regime ~0; nao medido o quanto o DStorage pesa [sem dado] | medio: invalidacao por arquivo; disco; politica de assets (cache local, nunca em `freakshow\`) | `VICTORY_DSTORAGE_CACHE_GB=100` |

Itens que **nao recomendo**: cache de texturas destiladas (ganho ~2% de CPU, secao 2), audio XMA offline (disco), suportar mais shaders wave64 para velocidade (secao 4: custa GPU), `lto=fat` sozinho (marginal),
`PORT_CBV` ligado sem `PORT_CONSTANTS` (nao engata, mas invalida o cache de shaders).

### Ordem pratica (uma coisa por rodada, jogo fechado antes de compilar)
1. Rodada de medicao (projeto 1) com o exe atual: `MEDIR=gpu` + `VICTORY_THIN_OPS=1` + `VICTORY_BARRIER_LOG=1`; depois `VICTORY_BARRIER_TEST=groups`. 2. Projeto 5 (variaveis de threads) e projeto 3 passo 0 (`ROOT_BIND_CACHE`, `UAV_DEDUP`): zero codigo.
3. Projeto 2 (contadores de RAM) e projeto 8 (cortes de RAM guiados por ele). 4. Projeto 4 (PGO). 5. Projeto 6 (aquecimento completo, de noite). 6. Projetos 7, 9, 10 so se os numeros dos itens anteriores apontarem para eles.

---------------------------------------------------------------------------------------------------------------------------------------

## 7. Riscos e requisitos gerais

- Disco: cabe tudo (um cache de texturas completo seria o unico que nao cabe). Aquecimento total de pipelines ~8-11 GB [H]; cache de DStorage ate ~100 GB.
- Politica de assets: nada derivado entra no repositorio; novos caches obrigatoriamente sob `VICTORY_CACHE_DIR`/`%LOCALAPPDATA%\VIctory`, passando por `victory_core::ensure_outside_repo`. Este documento cita hashes de shader e nomes de contadores,
  nao nomes de recurso do jogo nem dados dele.
- Mexer em `victory-shader` invalida TODAS as 20.134 traducoes (chave = hash das fontes, `shader_cache.rs:50-150`), a biblioteca de pipelines (320 MB) e o aquecimento (`warm-done`): custa ~minutos de `victory shaders` + 6 min de `warm --used` por refazer. Usar
  `VICTORY_SHADER_KEY=version` e subir `TRANSLATOR_VERSION` (`shader_cache.rs:26`) a mao para edicoes que nao mudam a saida.
- A cena medida e uma so (13 min de mundo, 14:34-14:47). Os numeros de GPU por comando sao de 27/11 com outro exe e modo de medicao. Nenhum ganho acima foi testado.
- Nada foi compilado nem executado nesta analise; nenhuma variavel foi alterada.
