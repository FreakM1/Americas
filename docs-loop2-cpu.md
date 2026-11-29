# Loop de CPU 2 - ciclos (agente "loop de CPU 2")

Base: `docs-loop-cpu.md`, `docs-alvos-cpu.md`, `docs-rodada4-7.md`, `docs-loop2-candidatos.md` (ranking do historico do autor). Evidencia real:
`logs\ultimo.log` (28/11 14:07-14:47, cena do barco, ultimos 12 blocos de 5 s = 14:46-14:47) e, para a GPU, `%LOCALAPPDATA%\VIctory\perfil\gpu-timing-resumo.txt`
(rodada de medicao de 27/11, "card's time by command"). **Nada foi rodado no jogo e NADA foi compilado em `bin\`**: por pedido do usuario o `bin\freak-play.exe`
(12.399.104 B, 28/11 15:52) ficou intacto. Validacao so por `cargo check`/`cargo test` na pasta `target\` (testes: 437 ok, 2 falhas antigas conhecidas; `watch` 43 ok com
`--test-threads=1`; `cargo xtask policy`: 293 files ok). Uma compilacao `Build-Native.cmd play` que eu tinha iniciado antes do aviso foi interrompida (cargo/rustc encerrados antes da copia final).
Backups `.orig` em `%LOCALAPPDATA%\Temp\loop2\` (list_thin, list, lib, host, queue, queue_behind, descriptor, descriptor_host, watch, draw). Todo ganho abaixo e HIPOTESE.

## 0. O que o log do barco diz (por quadro; 88-90 ms, 11,2 fps, 3.926 draws)
| Medida | Valor | Leitura |
|---|---|---|
| processo | 395 ms user + 66 ms kernel = 461 ms de CPU em 88 ms = 5,2 de 6 nucleos (87%) | quase saturado; so tirar trabalho (nao mover) reduz |
| `list::thin` | 31.129 chamadas em 229-236 ms (todas as threads), 212 listas = 7,4 us/chamada | **metade de toda a CPU**; nao ha perfil por tipo de chamada |
| listas resetadas | 43,2 ms/quadro (alocador+lista D3D12 de 212 listas, ~0,2 ms cada) feito pela thread `victory-late-wait` (e `land()` ao fim de cada submissao) | 9% da CPU; custo e do driver (nao medido por metade) |
| thread de submissao | 17,3 submissoes; entre elas 20,8 ms de relogio (so 9,8 rodando); dentro 46,1 user + 4,7 kernel; "12,6 ms esperando o lock" = na verdade a fase antes do lock (11,1 ms planejando passos no cartao + varredura) | ~60 ms de "preparing" = caminho critico |
| preparing | 6,7 write watch; 10,8 bytes sob escritas dos flights (75-100 mil runs, 239-284 paginas); 29,8 passos das listas (refreshes 17,0 em 37 flushes de ~7.900, ~6.900 "known to copy nothing"); 3,3 snapshots; 8,4 copias no cartao; 11,1 passos no cartao (6.150 fills de 480 B) | tudo ja tem versoes AVX2/paralelas |
| cartao | "nothing of ours queued" 31-36 ms (cartao 61-64% ocupado), 28-31 ms disso com a thread de submissao trabalhando; submissao esperou o cartao so 0-2,8 ms | **a GPU espera a CPU (31 ms ociosa por quadro), nao o contrario**. Com a CPU infinitamente rapida o quadro cairia para ~55-68 ms (15-18 fps) |
| locks dos trackers | guards: 135 esperas = 36,3 ms/quadro (todas as threads); ranges 1,0; journal 1,0+1,2 | thread do titulo parada nas faltas de escrita (231 faltas, 232 blocos tornados read-only/quadro); provavel preempcao do dono do lock com CPU saturada |
| relay | 61-70 ms "landing", dos quais 17 esperando o cartao e 11 fetches; ~33 ms de trabalho | roda ao lado, mas consome CPU |
| PORT_CBV | ligado, mas "0 tables read in place, 10.392 copied": precisa de `PORT_CONSTANTS` (PATCH_CONSTANTES=0 porque dobra a GPU) | os 6.000 fills/quadro e 10 mil CBVs/quadro ficam; e o preco da escolha |
| DROP 103 | 88-110 draws/quadro sem pipeline: 85/quadro = estagios do construtor de raios (desligado de proposito) + 6 shaders de compute que nao traduzem (`02384a60...`, `5dc3b259...`, `6f225b64...`, `926c46ba...`, `a10179ab...`, `6b82bc7d...`: 1 draw/quadro cada) | ~2,6% dos draws; custo de CPU desprezivel e nao explica os 68 ms de GPU |
| memoria | 19.125 MB privados; copias de buffers 2.864 MB, texturas host 2.818 MB, blocos de textura 3.392 MB, 1.523 listas vivas (154 MB de scratch), 57.233 texturas do titulo sem copia (21 GB de memoria do titulo) | ver docs-loop2-traducao-ram.md |

### Por que a GPU gasta 68 ms com 3,9 mil draws
Nao e o numero de draws. Na rodada de medicao de 27/11 (cada comando cronometrado), 4 dispatches de **compute** isolados custam 15-18 ms cada (hashes
`8cbd7f5b9ce7530c` 18,4 ms, `8b437ab61d8008fe` 17,6, `47d8c225abfcb246` 17,4, `528278df1274cb33` 15,6), mais `8f9eb68d0c6dd5cf` 13 ms, o mesh `f0c7efd2aceb2aaa` (160 comandos, 10,9 ms),
`17af85f170e66f30` 7,6, `f7fc6c984427fef3` 5,5, `f46117391dd81461` 5,2 e o indirect compute `6d7fe7745ab9c6d8` 5,1. A rodada e de outra hora e a medicao serializa tudo (soma > 68 ms),
mas a ordem de grandeza aponta para poucos shaders de compute pesados (traduzidos GCN wave64 -> DXIL wave32, ver o outro agente), mais ~857 esperas globais de UAV por quadro (grupos de barreira do titulo)
+ 2 por clamp indirect (180/quadro) e 6.000 fills. Nao ha atalho de CPU para isso: reduzir exige tradutor (LDS/wave64) ou saltar passes (PULAR_PASSES, image).

## Ciclo 1 - esperas globais de UAV (GPU + comandos do host) e instrumentacao
- Evidencia: `list.rs:2178` (`barrier_groups`) e `list.rs:2140` (`sync`) gravam um `ResourceBarrier` UAV global (resource nulo) a cada grupo/sync do titulo, sem olhar o conteudo (`_groups` ignorado); log: 857/quadro + `indirect.rs:~520` 2 por clamp.
- Candidato C1a `VICTORY_UAV_DEDUP=1` (`list/thin.rs` `translate`/`uav_repeats`, `list.rs wait_repeated`): uma espera que repete DIRETAMENTE a anterior (so chamadas de estado entre elas; qualquer draw, dispatch, copia, clear, barreira legada, targets, reset zera) nao grava nada; a parte de estado (`State::synced`) continua. So em THIN=1.
  Ganho: desconhecido (o log passa a contar "directly after another" mesmo desligado). Risco: baixo-medio. Testes: `a_wait_repeats_only_over_calls_of_a_state`, `the_names_stand_at_the_numbers_of_the_calls`.
- Candidato C1b `VICTORY_BARRIER_LOG=1` (`loop2.rs shapes_of/note_groups`): le (com `host::read_into`) os grupos do titulo (layout D3D12 enhanced barriers: tipo, contagem, ponteiro; global 16 B, textura 64 B, buffer 40 B) e lista as formas (sync/access/layout) mais comuns. E o passo que decide se a maioria das 857 esperas pode virar espera estreita. Testes `loop2::tests`.
- Instrumentacao sempre ligada (poucos atomics por lista): tempo do `allocator.Reset()` vs `list.Reset()` (`host.rs HostList::reset`), e "lists finished translating ... N ms after the title closed them" (`list/thin.rs Front::close`, `Recording::run`): diz se a traducao esta no caminho critico. `VICTORY_THIN_OPS=1`: tempo por tipo de chamada (draw, tables, constants...).
- Descartado: pular o grupo por classificacao de acessos (risco de imagem sem saber o que o titulo manda; fica para depois do log de C1b); elidir a 1a espera do clamp indirect (janelas/batches ja agrupam; hint por thread-local e fragil); FRESH_OPEN/reset lazy (o custo e do driver, so mover).

## Ciclo 2 - threads em 6 nucleos
- Evidencia: o titulo roda so 9,8 ms dos 20,8 ms entre submissoes e a submissao 50,8 dos 63,4: ~25% do quadro a thread critica nao esta rodando; helpers com prioridade acima do normal, tradutores normais, relay e late normais.
- Candidato C2 (`loop2::set_priority`; `list/thin.rs`, `queue/behind.rs`, `host.rs`): variaveis `VICTORY_THIN_PRIORITY`, `VICTORY_SUBMIT_PRIORITY` (padrao 1), `VICTORY_RELAY_PRIORITY`, `VICTORY_LATE_PRIORITY`, valor -2..2; vazio = como hoje (nenhuma chamada ao sistema). Teste `a_priority_is_between_lowest_and_highest_or_the_default`.
  Ganho: so se o log "after the title closed them" mostrar atraso de traducao ou se a preempcao for o problema (36 ms de espera no lock dos guardas sugere isso). Risco: nenhum de imagem; pode piorar o FPS.
- Descartado: `PIPELINE_WORKERS`/`THIN_THREADS` (so variaveis, ja em docs-alvos-cpu 2.2), spin antes do park nos tradutores (queima CPU num 6c/6t).

## Ciclo 3 - portes do historico do autor (ordem do coordenador)
- A5 (2de963d + 13dca45): `VICTORY_QUEUE_DUE_OUTSIDE=1` (`descriptor/host.rs`: `due_and_census`, `Due::order`, `texture_slots_due`/`_known`) e `VICTORY_VIEW_ONCE=1` (`draw.rs`: a view do slot lida uma vez por vez do slot, 3-4 leituras sob o lock de leitura da tabela). Testes: `descriptor` 55 ok (inclui comparacao `due_and_census` x `census`). Risco muito baixo; ganho: o do autor (1-5 ms de lock por passada; 86-383 ms de espera por 5 s), nao medido aqui (seu log: 5.900 slots esperando, 10,7 ms olhando slots).
- A3 (4eead67/144aca0/89fd936): `VICTORY_PLACED_WORDS=1` (palavras de padding da descricao do recurso e da view fora do shape; `descriptor.rs placed_record`) e `VICTORY_OWNERLESS_VIEWS=<n>` (teto de entradas sem dono; `Views::entry_kept`, so rastreia com teto). Seu log: shapes 8.421 -> 1.422.020 em 18 min, ~1.300/s, teto de 4.194.304 em ~54 min. Testes `trimmed_placed_views_ignore_unused_words`, `ownerless_entries_are_capped`. Risco baixo-medio (muda a chave das views).
- A2 (71fb272): `VICTORY_GUARD_HOT=<ms>` (`watch.rs`: `hot()`, `Guards.opened` guarda (Instant, descanso), `rests` usa `rest.max(hot)`, entradas esquecidas em `title_memory_changed`). Ataca os 36 ms/quadro de espera no lock dos guardas. Teste `a_block_opened_again_and_again_rests_longer`; `cargo test watch --test-threads=1` 43 ok. Risco medio-baixo (mais bytes copiados, nada perdido).
- Nao feitos: A4 TEXBACK_ASYNC (190 linhas, thread nova; fica o passo de medicao), A1 SOFT_VIEWS (alto risco, so se o log `M` do DSTORAGE_LOG justificar), A6 FAULT_UNLOCKED (alto risco).
- Considerado e descartado por falta de ganho mensuravel: `constant_slot` (6.000 slots/quadro, RwLock + AddRef compartilhado: ~1 ms), `COPY_BESIDE/STORE_BESIDE` (231 faltas/quadro hoje, 1/3 delas = ~1 ms), mover `nothing_new` dos flushes para helpers (faria perguntas extras ao kernel), `quick_find`/SipHash (sem contador).

## Implementado-sem-compilar-em-bin (precisa de `Build-Native.cmd play` quando o usuario quiser)
Arquivos: `crates/victory-gpu/src/loop2.rs` (novo), `lib.rs`, `list.rs`, `list/thin.rs`, `queue/behind.rs`, `host.rs`, `descriptor.rs`, `descriptor/host.rs`, `draw.rs`, `watch.rs`. O `shader_cache.rs`/tradutor nao foi tocado (cache de shaders intacto).
Todas as opcoes novas estao em `launcher\options-loop2.json` (14 entradas; **o launcher precisa carregar o arquivo**; THIN, JOIN_PARTS, QUEUE_MARKS/BATCH, WC_NO_BACK, FRESH_OPEN ja estao em options.json/options-extra.json).

## Variaveis a testar quando compilar (uma por rodada, nesta ordem; comparar ms/frame, preparing, copying back, "guards N waits")
0. Medicao (1 sessao no barco): `VICTORY_BARRIER_LOG=1` + `VICTORY_THIN_OPS=1` (+ `VICTORY_DSTORAGE_LOG=%LOCALAPPDATA%\VIctory\stream.log`). Ler as linhas novas: "waits for every earlier shader write ... directly after another", "host list resets ... allocator's ... list's", "lists finished translating ... after the title closed them", "list calls translated ... per kind", "barrier group calls per frame".
1. Sem codigo novo: `VICTORY_GUARD_REST=10000` depois `30000`; `VICTORY_THIN=0` e `VICTORY_JOIN_PARTS=0` (o autor mediu 14 fps com THIN=1+JOIN_PARTS=8 contra 21-28 com ambos desligados num Ryzen 5 9600X de 6 nucleos: hipotese; o usuario usa os dois ligados); `QUEUE_MARKS=1`+`QUEUE_BATCH=1`; `WC_NO_BACK=1`+`_MIN_KB=1024`.
2. Codigo novo, baixo risco: `VICTORY_QUEUE_DUE_OUTSIDE=1`, `VICTORY_VIEW_ONCE=1`, `VICTORY_UAV_DEDUP=1`.
3. Prioridades: `VICTORY_LATE_PRIORITY=-1`, `VICTORY_THIN_PRIORITY=1`, `VICTORY_SUBMIT_PRIORITY=2` (uma por vez).
4. `VICTORY_GUARD_HOT=50` (se o passo 1 mexeu nos "guards N waits"); sessoes longas: `VICTORY_PLACED_WORDS=1` + `VICTORY_OWNERLESS_VIEWS=1048576` (conferir manchas em rostos/texturas).

## Honestidade
Nenhum ganho foi medido; o ciclo 1 e a instrumentacao existem para que a PROXIMA rodada diga onde estao os 229 ms de traducao e os 43 ms de reset. O ganho esperado de novos candidatos de CPU sem perfil e marginal: parei em 3 ciclos.
