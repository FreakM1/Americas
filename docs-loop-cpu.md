# Loop de CPU - ciclos (agente "loop de CPU")

Base: `docs-alvos-cpu.md` (nao repetido aqui). Evidencia real disponivel: `logs\anterior.log` (cena pesada, 9776 linhas)
e `logs\ultimo.log` (so carregamento, 129 linhas, sem F3 de cena pesada). Todo ganho e HIPOTESE (nada medido no jogo).
Fase 1 (so analise) enquanto `docs-rodada4.md` nao existe / ha cargo-rustc rodando.

## Ciclo 1 - flags de build / telemetria em release: feature `play`
- Evidencia: `list::thin` no anterior.log: "7931 calls in 78.4 ms (all threads), 92 lists" = ~9,9 us/chamada; outra amostra
  1315 em 22 ms = ~16,7 us/chamada. Isso e tradutor, nao cronometro, mas cada chamada ainda paga o que o `diagnostics` poe em volta.
- Custos de `diagnostics` achados: `#[global_allocator] HEAP: Counting` (`copystat.rs:~429`, 2 atomics por alloc/free);
  `list.rs:160-175 with_state` 2 leituras de relogio + `copystat::recorded` por chamada (~36k/quadro) salvo
  `VICTORY_LEAN_RECORD=1`; teto de log TRACE (`victory-core/src/logging.rs:14`) que mantem os `debug!/trace!` com checagem de callsite.
- Candidato C1 (risco BAIXO de imagem, medio de compilacao): feature `play` = `diagnostics` (para tudo compilar, F3/F1/PULAR_PASSES
  continuam) MENOS o alocador contador, MENOS o cronometro por chamada de lista (lean_record() vira true em `play`),
  e sem `victory-core/diagnostics` (teto de log volta a INFO). Arquivos: `crates/victory-gpu/Cargo.toml:27`,
  `copystat.rs:~428`, `list.rs:~160`, `crates/victory-hle/Cargo.toml:54`, `apps/victory/Cargo.toml:30`.
  Ganho esperado: 2-6% da CPU [chute]. Contadores baseados no alocador (MB alocados) mostram 0 no build play.
  Nao e `VICTORY_*` (e build); o exe novo e separado: `bin\freak-play.exe` (nao sobrescreve freak.exe). Proposta p/ .cmd: `COMPILACAO=jogar`.
- Descartado: build release puro sem F3 (perde painel/menu/PULAR_PASSES, ver docs-alvos-cpu 1.1).

## Ciclo 2 - faltas de escrita / memoria do titulo (COPY_BESIDE, STORE_BESIDE, WRITE_SITES, INPLACE)
- Sem codigo novo: ja existem no `titlewrite.rs`/`inplace.rs`. Evidencia: anterior.log mostra copias de titulo de 24-52 MB/quadro
  (`copied from 0xb31050000...: 52.63 MB/frame`), coerente com o alvo "copies 36.5 ms / 43 MB" do docs-alvos-cpu 1.3.
- Candidatos so de exposicao (options-loop.json): `VICTORY_COPY_BESIDE=1`, `VICTORY_STORE_BESIDE=1`, `VICTORY_WRITE_SITES=<arquivo>`
  (remenda bytes do exe: risco medio, desligado), `VICTORY_INPLACE=1` (nivel 1; nao combinar nivel 2 com LATE_WAIT).
- Ganho: desconhecido; nunca testado neste PC.

## Ciclo 3 - build nativo (skylake) persistente
- `bin\freak-native.exe` e `target-nativo\diag\freak.exe` = 27/11 18:52, apos `freak.exe` 18:48; `victory.exe` nativo e de 04:37 (velho, nao usado).
  Estao em dia com o ultimo codigo do projeto (nada mais editado depois). Receita ficava so em texto da skill -> script `tools\Build-Native.cmd`
  (`RUSTFLAGS=-C target-cpu=skylake`, `--target-dir target-nativo`), tambem para `play`. Nao toca no config global.

## Ciclo 4 - `Rdpru` emulado por excecao (`victory-loader/src/console_insn.rs:599`)
- Evidencia: `ultimo.log` lista "emulated (logged once)" so para `ClzeroLoop`, `Monitorx`, `Mwaitx`; nenhuma linha
  "console CPU instructions emulated so far" (so aparece a partir de 65536). Rdpru nunca apareceu. DESCARTADO por falta de custo medido.
  (Monitorx/Mwaitx: ja tratados por MWAITX_SLEEP.)

## Ciclo 5 - `quick_find` (`shadow.rs:5128-5164`) e mimalloc
- Sem contador de acertos/erros no log -> nao ha como medir; `docs-alvos-cpu 2.6` ja diz o mesmo. DESCARTADO ate existir contador.
- mimalloc: so no build play e so com evidencia de `RtlpAllocateHeap` quente; nao ha perfil. DESCARTADO.
- Log em release: `list.rs:2105 wait_for` loga so as 12 primeiras (SEEN atomico) - barato, nada a fazer.

(Secao de implementacao abaixo, preenchida depois da rodada 4.)

## Implementacao (apos docs-rodada4.md)
- Feature Cargo `play` (sem variavel VICTORY_*; e escolha de exe). Editados (backups em `%LOCALAPPDATA%\Temp\loopcpu\*.orig`):
  `crates/victory-gpu/Cargo.toml` (`play = ["diagnostics"]`), `copystat.rs` (`#[cfg(not(feature="play"))]` no `#[global_allocator]`),
  `list.rs` (`lean_record()` = true em play), `crates/victory-hle/Cargo.toml` (`play`), `apps/victory/Cargo.toml` (`play` sem `victory-core/diagnostics`).
- Build: `cargo build --locked --profile diag -p victory --features play --target-dir target-play` -> `bin\freak-play.exe` (12,0 MB);
  nativo `RUSTFLAGS=-C target-cpu=skylake ... --target-dir target-play-nativo` -> `bin\freak-play-native.exe`. `bin\freak.exe`/`freak-native.exe` intactos.
  Script: `tools\Build-Native.cmd play`. `tools\Update-Bin.cmd` NAO foi alterado (nao copia play).
- Testes `cargo test -p victory-gpu` (sem play): 354 ok, 2 falhas conhecidas (host_list_budget..., warp_batch...).
- Nao verificado: o exe play nunca foi rodado; contadores de memoria alocada ficam 0; F3 deve existir mas nao foi aberto (o menu F1 foi removido depois; F3 agora empilha a pagina de detalhe).
