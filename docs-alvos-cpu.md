# Alvos de CPU ainda abertos (i5-9400F 6c/6t, tudo a 100%)

Estudo SO DE LEITURA (nenhum codigo editado, jogo nao rodado, **nenhuma medicao nova**). Todo ganho abaixo e
estimativa de leitura de codigo, marcada [chute] ou [doc] (numero que o proprio codigo/log antigo cita). Caminhos
relativos a `freakshow\`. Ja feitos e fora desta lista: WAIT_BACKOFF, MWAITX_SLEEP, LEAN_RECORD, IA_DEDUP,
RECYCLE_DEFERRED, ENTRY/TARGET_MEMO, ROOT_BIND_CACHE, SYNC_FINE, FRONT_PLAN, SEND_CHANGED, HELPER_PRIORITY, thin LTO,
codegen-units=1.

## 0. Como esta o build hoje (verificado)

- `Cargo.toml:72-81`: `[profile.release]` = `debug="line-tables-only"`, `lto="thin"`, `codegen-units=1`; `[profile.diag]`
  herda. `opt-level` = 3 (padrao). Sem `panic`, sem `strip`, sem `overflow-checks` (ja off em release).
- `.cargo/config.toml`: so o alias `xtask`. **Nenhum RUSTFLAGS** (sem `target-cpu`).
- `rust-toolchain.toml`: 1.98.1, perfil `minimal` (sem `llvm-tools`, necessario para PGO).
- `tools\Update-Bin.cmd`: copia `target\diag\freak.exe` -> `bin\freak.exe` e `target-nativo\diag\freak.exe` ->
  `bin\freak-native.exe`. Ambos sao **perfil diag com feature `diagnostics`** (receita em
  `.claude\skills\victory-port\SKILL.md:41-42`). O `Play-Freak.cmd:175-181` usa `bin\freak.exe` salvo `COMPILACAO=nativa`.
- Estado de `bin\`: `freak.exe` 27/11 18:48 e `freak-native.exe` 18:52 (o nativo e do mesmo dia; confirme que foi
  recompilado depois da ultima porta, senao e velho).
- Alocador global: so existe um, `crates/victory-gpu/src/copystat.rs:429` (`Counting` em volta de `System`/HeapAlloc),
  e **so entra com `diagnostics`** (`lib.rs:21-26`: `copystat` e `cfg(feature="diagnostics")`).
- `crates/victory-core/src/logging.rs:12-30`: com `diagnostics` o teto de nivel e TRACE (checagem de callsite nos
  `debug!/trace!`); sem ele e INFO. Filtro do .cmd: `warn` + 4 modulos em `info` (`Play-Freak.cmd:228`) - barato.

## 1. Prioridade ALTA (maior ganho esperado / melhor relacao risco)

### 1.1 Build de jogar SEM `diagnostics`, mas mantendo F3/F1 (codigo + build)  [ganho: 3-8% da CPU, chute]
- O que sai: alocador contador (2 atomics por alloc e por free, `copystat.rs:379-429`), `copystat::range/compared`
  (Mutex<HashMap> por refresh, `host.rs:8055`, `3656`, `4009-4041`, `5213`), cronometros por chamada de lista
  (`list.rs:160-175`, ja dava para cortar com LEAN_RECORD), `timeline::span` (flag por span), `ab::` (A/B), ~600 blocos
  `cfg(feature="diagnostics")` (`grep` = 601 linhas) sobretudo em `descriptor/host.rs`, `draw.rs`, `shadow.rs`.
- **Obstaculo real (por que ainda nao foi feito):** a feature tambem liga coisas que o usuario usa: painel F3 e menu
  F1 (`host.rs:3781-3784`: `mod panel`/`mod menu` sao `diagnostics`), `VICTORY_SKIP_PIPELINES`/PULAR_PASSES
  (`pipeline.rs:511,527,534,550,558`) e `VICTORY_AB`. Um `cargo build --release` puro perde F3, F1 e PULAR_PASSES.
- Como fazer (menor mudanca): criar uma feature nova `play` em `victory-gpu/Cargo.toml` (e repassar em
  `apps/victory/Cargo.toml` `[features]`), trocar so nos 3 pontos acima `feature="diagnostics"` por
  `any(feature="diagnostics", feature="play")` (panel, menu, pipeline.rs skip). Depois
  `cargo build --locked --release -p victory --features play` -> pasta propria (`--target-dir target-jogar`).
  O codigo de contadores (`copystat`, `Counting`, `timeline`) continua fora.
- Risco: medio-baixo de compilacao (alguns `#[cfg]` ligam o painel a contadores que so existem em diag; o compilador
  aponta cada um). Sem risco de imagem. **Ativar:** nova entrada `COMPILACAO=jogar` no `Play-Freak.cmd` (runner
  `bin\freak-play.exe`); A/B contra `freak.exe` comparando `ms/frame` e CPU no F3 na mesma cena. Nao sei se o painel
  F3 depende de counters de copystat; se depender, aparecem como 0.

### 1.2 Evitar as faltas de escrita guardadas: COPY_BESIDE / STORE_BESIDE / WRITE_SITES  [ganho: ate alguns ms/quadro de CPU somada, chute]
- `crates/victory-gpu/src/titlewrite.rs:9-24` documenta: ~590 faltas de escrita por quadro, cada uma uma excecao +
  `VirtualProtect` (~5 us, serializado no processo) + reproteger. 1/3 do tempo em falta e o `memcpy` do titulo; o resto
  sao stores soltos (flag, refcount, free list). `titlewrite.rs:70,78`: `VICTORY_COPY_BESIDE=1` e
  `VICTORY_STORE_BESIDE=1` (off por padrao, nao estao no `Play-Freak.cmd` nem no `launcher\options.json`).
  `VICTORY_WRITE_SITES=<arquivo>` (`titlewrite.rs:259-275`, `victory-loader/src/write_sites.rs`): aprende em uma rodada os
  pontos do codigo que escrevem o que ja esta la e na proxima partida os remenda para "olhar primeiro" ("um quinto das
  faltas de escrita de um quadro num so lugar", `write_sites.rs:5-8`).
- **Sem mudanca de codigo.** Ativar so por variavel, uma por rodada: `COPY_BESIDE=1`; depois `+STORE_BESIDE=1`; depois
  `WRITE_SITES=%LOCALAPPDATA%\VIctory\write_sites.txt` (rodada 1 aprende, rodada 2 usa). Medir a linha "title's writes
  beside the guards" (`copystat.rs:1220`, so diag) e `ms/frame`.
- Risco: MEDIO (mexe em como o titulo escreve em memoria guardada; o proprio autor deixou off; WRITE_SITES remenda
  bytes do exe do jogo - regra de ouro 5 da skill). Se aparecer imagem corrompida, desligar. Nunca testado neste PC.

### 1.3 `VICTORY_INPLACE=1` (placa le a memoria do titulo, sem copia)  [ganho: tira parte de "copies 36.5 ms / 43 MB", chute]
- `inplace.rs:64-80`: nivel 1 abre janelas de memoria privada do titulo como heap do host (buffer "placed"), sem copiar.
  `VICTORY_INPLACE_MB` (padrao 4096) trava paginas na RAM. Nivel 2 tambem buffers, **nao combinar com LATE_WAIT**
  (o .cmd usa LATE_WAIT=3) -> usar so nivel 1.
- Risco: medio (o titulo nao pode decommit/free/protect enquanto a janela esta aberta, erro 87; "nunca visto" segundo o
  codigo). `config.txt` mostra `PLACED_ORDER=1` ligado, mas `INPLACE` nao. **Ativar:** `VICTORY_INPLACE=1` (+ `INPLACE_MB=2048`
  se a RAM apertar). Sem ganho garantido: so ajuda memoria que nao e view/pool.

### 1.4 `-C target-cpu=native` / `skylake` + conferir o `bin\freak-native.exe`  [ganho: 0-3%, chute; doc anterior diz o mesmo]
- Ja existe `target-nativo\` (RUSTFLAGS manual, nao esta no repo). O codigo quente (`shadow.rs word_runs_avx2`
  2144-2260, `safecopy.rs`, `indirect.rs`, `host/torn.rs`) usa intrinsics com `is_x86_feature_detected` ou asm AVX2 fixo;
  blake3/zlib-rs despacham sozinhos. O ganho vem de auto-vectorizacao/BMI2/FMA no resto (tradutor de listas, shader).
- Persistir sem quebrar outros PCs: NAO por `.cargo/config.toml` global. Criar `xtask` ou `tools\Build-Native.cmd` com
  `set RUSTFLAGS=-C target-cpu=skylake` (Coffee Lake = skylake; `native` serve igual) e `--target-dir target-nativo`.
- Risco: nenhum de imagem; o exe nao roda em CPU sem AVX2. Lembrar de rebuildar a cada porta (hoje manual).

## 2. Prioridade MEDIA

### 2.1 Alocador `mimalloc` (so no build de jogar)  [ganho: 0-4%, incerto]
- Hoje: HeapAlloc do processo (sem `mimalloc`/`jemalloc` no workspace; `Cargo.toml:14-45`). O heap do processo e
  compartilhado com D3D12/driver (docs: "process heap segments" 3,5 GB). Candidatos de alocacao por chamada: `Vec`
  `elements` por slot em `draw.rs rectangles()` (~4423-4430, 32 slots x filtro por draw de retangulo), `vec![0u8; n*3*stride]`
  em `defer_host_read` (~4440), `busy: Vec` em `shadow.rs:3980`, `looked: Vec` por 256 slots em `draw.rs:1083`,
  `Vec<Refresh>` por passe. Sao poucos e pequenos; contenção do heap so aparece se o perfil mostrar `RtlpAllocateHeap`/
  `ntdll` quente. **Meca antes** (`MEDIR=cpu`, `VICTORY_PROFILE`, `Play-Freak.cmd:319-323`).
- Como ativar (so se medir): em `apps/victory/src/main.rs` (ou `victory-core`) `#[cfg(feature="mimalloc")] #[global_allocator]`
  + dependencia opcional; incompativel com o contador `Counting` (so um `global_allocator`) => so no build 1.1. Risco: baixo;
  muda `Cargo.lock` e compila C (precisa MSVC `cl`, ja presente). Pode AUMENTAR RSS (cache por thread) com 18 GB privados.

### 2.2 Limites de threads vs 6 nucleos  [ganho: incerto, pode ser negativo]
- `Play-Freak.cmd:155-158`: THIN=4, UNDER=3, VIEW=3, PIPELINE_WORKERS=3 (+ WIDE default 2 `shadow.rs:1561`, LAND 1
  `land.rs:54-55`, MAP 1, dstorage = `available_parallelism` (6) leitores `dstorage.rs:326,632`, decodificador XMA
  `audio.rs:688-700` com `park_timeout(2 ms)`, poll de input 8 ms `gameinput.rs:65`) mais as threads do TITULO, tudo em
  prioridade ALTA (`start /high`, `Play-Freak.cmd` ~l.250; `HELPER_PRIORITY` sobe ainda mais as helpers). Em 6c/6t a soma
  excede os nucleos; trocas de contexto e fila custam. Testar `THIN_THREADS=3`, `UNDER_THREADS=2`, `VIEW_THREADS=2`
  (so variavel, uma por rodada). Pode piorar o tempo da thread critica; nao ha medicao. `PIPELINE_WORKERS=3` pesa so
  ate o livro de pipelines esvaziar.

### 2.3 PGO (`-Cprofile-generate` / `llvm-profdata`)  [ganho: 5-15% no tradutor de listas, chute de literatura; o doc sley diz o mesmo]
- Exige `rustup component add llvm-tools-preview` (toolchain esta `minimal`), uma rodada de coleta no jogo e o
  `.profdata` ligado a cada rebuild. Trabalhoso e fragil; so depois de 1.1 e 1.4. Risco: so de build. Alternativa
  mais simples: `lto="fat"` (+0-3%, link bem mais lento) em `Cargo.toml` profile proprio `[profile.jogar]`.

### 2.4 Rodar o build `diag` apenas quando for medir (processo, nao codigo)
- Enquanto 1.1 nao existe, `COMPILACAO=normal|nativa` ambos sao diag. Registrar no skill que "jogar" != "medir".

### 2.5 `VICTORY_ASYNC_SUBMIT=1` e `VICTORY_WIDE_MERGE=1` (off por padrao)
- `queue/behind.rs:643-656` (preparacao do submit em thread nossa; ja e implicado por `thin::wanted()` com THIN=1 se
  `started()`) e `host.rs:2184` (merge de ~630 pedacos em 8 threads). Em 6c/6t saturado so tiram trabalho da thread
  critica, nao reduzem CPU total (o doc sley diz o mesmo para FRONT_PLAN). Baixo ganho de CPU; mencionados por
  completude. `RELAY=2` ja ativo faz o equivalente em `land`.

### 2.6 `quick_find` invalidado a cada mudanca de buffers  [ganho: ate ~7% das threads de gravacao, [doc] do proprio codigo]
- `shadow.rs:5128-5164`: o cache por thread (`FOUND`) vale so enquanto `BUFFERS_CHANGED` nao muda; registrar/liberar
  qualquer buffer do titulo (streaming) invalida o cache de TODAS as threads, e o fallback e um `RwLock::read` +
  `BTreeMap::range(..).rev().take(64)` (`5278-5300`) por buffer de vertice/indice por draw (4600 draws/quadro). Ideia:
  guardar no cache por-thread uma geracao por regiao (ou so invalidar se o `unregister` for da faixa cacheada). Codigo
  novo, risco medio (corrida com `unregister`; o comentario na l.5149 mostra que ja houve cuidado). Chave sugerida:
  `VICTORY_QUICK_FIND_RANGE=1` (default 0). So vale se o log mostrar muitos misses (hoje nao ha contador de acertos).

## 3. Prioridade BAIXA (micro, medir antes de mexer)

| # | Onde | O que | Ganho (chute) | Risco |
|---|------|-------|---------------|-------|
| 3.1 | `draw.rs:4368-4380`, `~4623`, `pipeline.rs:472-477` | `host_pipeline()` chamado 2-3x por draw (`prepare_for`, `completes_rects`, `drew`), cada um faz `p.used` atomics + `OnceLock::get`; cachear o `&HostPipeline` no `State` ao fazer `bind`. | <0,5 ms/quadro | baixo |
| 3.2 | `draw.rs:1633` | `[D3D12_VERTEX_BUFFER_VIEW; 32]` zerado a cada draw (512 B); usar `MaybeUninit`/so ate `count`. | desprezivel | baixo |
| 3.3 | `list.rs:1877` (`count_draw`), `draw.rs DRAWN/DROPPED` | `fetch_add` em contador global compartilhado entre 5 threads de gravacao = linha de cache disputada; passar para contador por thread (como `copystat::Bank`, que ja faz isso). | <0,5 ms | baixo |
| 3.4 | `list.rs:160-175` `with_state` | `Mutex` do `State` travado a cada chamada (36 k/quadro, sem disputa mas lock+unlock). Trocar por `UnsafeCell` so e seguro se o titulo nunca usar a mesma lista de duas threads (a API D3D12 proibe, mas o `Mutex` esta ali por defesa). | ~0,5-1 ms somados | MEDIO (sem rede de seguranca) - nao recomendo sem prova |
| 3.5 | `draw.rs:1148`, `779` | `HashMap` com SipHash (std) em `unwatched`; trocar por `AddressHash` (ja existe em `host.rs`). So preenchido se `UNWATCHED_FRAMES>1` (padrao 1) => nao alcancado. | 0 hoje | baixo |
| 3.6 | `shadow.rs:972 Flights`, `685`, `memory.rs:241-253` (6 HashMap SipHash) | trocar hasher por `AddressHash`. `Flights` e por-declaracao; `memory.rs` so em `raw views`. | <0,3 ms | baixo |
| 3.7 | `descriptor/host.rs:204 away`, `640-647` | `Mutex<HashMap<u32,..>>` SipHash; hot? so se `heap sync` aparecer no perfil. | incerto | baixo |
| 3.8 | `shadow.rs:5151` | `fence(SeqCst)` (mfence ~30 ciclos) em cada hit de `found()`; trocar por acquire/release exige re-provar a corrida descrita no comentario. | desprezivel | ALTO (concorrencia) - nao fazer |
| 3.9 | `audio.rs:688-700` | decodificador XMA acorda a cada 2 ms (500/s) mesmo sem trabalho; usar `park()` sem timeout quando nao ha voz ativa. | ~0,2% de 1 nucleo | baixo |
| 3.10 | `victory-loader/src/console_insn.rs:599` (`Rdpru`) | e emulada por excecao a cada chamada (so `Clwb`/`mwaitx`/`clzero` sao remendadas). Se o titulo chamar `rdpru` em loop, e uma excecao por chamada (~2-5 us). **Verificar o contador `emulated`** (`console_insn.rs:643`, log) antes de qualquer coisa. | desconhecido | medio |

## 4. O que NAO vale (ou ja esta certo)

- `panic="abort"`: ha `catch_unwind` em 7 arquivos (`descriptor.rs`, `host/aside.rs`, `land.rs`, `list/thin.rs`,
  `pipeline/make.rs`, `queue/behind.rs`) que dependem de unwind; quebraria o isolamento de falhas.
- `opt-level`, `codegen-units`, `thin LTO`: ja no melhor custo/beneficio; `lto=fat` e marginal (2.3).
- Hashing: o caminho quente ja usa hashers proprios (`AddressHash`, `PageHash` em `host.rs:2281-2295`, `draw.rs:475-485`,
  `watch.rs:127`); `blake3`/`zlib-rs` fora do quadro (so build de cache, pipelines, replay). `ahash`/`fxhash` nao agregam.
- SIMD: comparacao/copia de memoria do titulo ja e AVX2 (`shadow.rs word_runs_avx2`, `safecopy.rs`, `torn.rs`,
  `indirect.rs`). Resto e DXBC->DXIL (offline, cache).
- Afinidade/prioridade: `SUBMIT_CORE`/`FAST_CORES` so servem a CPU hibrida (i5-9400F tem nucleos iguais, no-op,
  `cores.rs:fast_of`). Prioridade ja alta (`/high`, `runtime.rs:284 ahead_of_other_programs`).
- Spans/telemetria: `timeline::span` e uma leitura de flag com `diagnostics` e nada sem ele; painel F3 a cada 250 ms
  (`panel.rs:23`) e barato. Logging em `info` so em 4 modulos.
- Paginas grandes (`MEM_LARGE_PAGES`): incompatível com guardas de escrita por pagina 4 KB (`watch.rs`).

## 5. Fora do codigo (sistema), mas pode pesar nos 6 nucleos

- Antivirus (MsMpEng) lendo os arquivos do jogo e `%LOCALAPPDATA%\VIctory\cache-pareto` a cada leitura do DirectStorage
  emulado: excluir a pasta do jogo e do cache do Defender (nao medido).
- Plano de energia "Alto desempenho", Modo de Jogo, fechar overlay/launchers (a skill ja avisa que programas em
  prioridade normal atrasam o carregamento, `runtime.rs:284`).

## 6. Ordem de teste sugerida (uma por rodada; comparar `ms/frame`, "preparing", uso de CPU no F3)

1. Sem codigo: `COPY_BESIDE=1`, depois `STORE_BESIDE=1`, depois `WRITE_SITES` (1.2); `INPLACE=1` (1.3); `THIN_THREADS=3` (2.2).
2. Recompilar nativo atualizado (1.4) e conferir `bin\freak-native.exe` contra `target-nativo`.
3. Implementar a feature `play` (1.1) e medir A/B; so entao mimalloc (2.1) no mesmo build.
4. Perfil `MEDIR=cpu` para decidir 2.6/3.x; PGO (2.3) por ultimo.

Incerteza geral: nenhum numero foi medido aqui; a CPU de um 6c/6t saturado nao cai so por mover trabalho entre
threads (ver docs-sley-achados.md), entao so itens que **eliminam** trabalho (1.1, 1.2, 1.3, 2.6) reduzem CPU total.
