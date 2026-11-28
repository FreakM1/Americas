# Achados do fork "soldsawn 8GB" (victory-nvidia-8gb) contra o nosso codec-d--cool_fox

Leitura apenas (git log/show/diff dentro do fork; nada executado, nada compilado, nada editado no projeto).
Fork = base fxceless 085ee7c + ~30 PRs mesclados (HEAD c09a44e). Nosso codigo (linhagem Belobug) esta
**na frente do fork** em quase toda a parte de CPU de GPU (guardas, mirror, SAFE_COPY, KNOWN_HOLES, pool de
texturas, batching de remaps). Por isso a lista de "vale portar" e curta; o resto esta em "Descartado / ja temos".

## 0. O que o nosso proprio logs\ultimo.log (27/11 18:12-18:19) ja mostra

- Quadro de mundo: **104 ms, 4643 draws, 82 ms "preparing"** = CPU. Dentro dele: `copies 36.5 ms (43 MB)`,
  `copying back 35.3 ms`, `heap buffers 14.3 ms`. A GPU esta ~12% ocupada pela contagem da camada ("nothing of ours
  queued 29 ms"). Ou seja: **qualquer ganho de GPU (ALIAS_ONCE, INDIRECT_GATHER, CLAMP_WAITS) nao ajuda o usuario**;
  so reducao de CPU ajuda.
- VRAM: budget 6931 MB, em uso 5965 MB, **"passes that made none for lack of room: 0"**. Ou seja, hoje as texturas
  NAO estao faltando por falta de VRAM; as manchas pretas de textura nao vem de "sem room". (22703 copias vivas
  2279 MB; 53175 soltas / 3668 refeitas: ha vai-e-volta, mas pequeno.)
- **6 shaders de compute NAO traduzem** e seus draws/dispatches sao descartados:
  `no wave32 lowering for this wave64 program is not supported`, hashes 02384a60fda6f2d0, 5dc3b25986622949,
  6b82bc7d22016cb5, a10179ab7eda0dc3, 6f225b641c5b0708, 926c46bab3b86bd6 (igual no anterior.log). E o caso exato
  que o fork resolve com a "forma pareada" (WAVE_PAIRS, item 2). Sao candidatos a manchas/blocos pretos
  (o fork lista: tracos de espaco de tela, particulas, rastros de decal, mascara de sombra de cabelo, alpha resolve).
- `texback: a texture copied back could not be tiled e=Unsupported mip=0 slice=0` (1x): um dos 4 tipos de textura de
  agua copiados de volta (`256x256f41,256x256f16,64x64f16,128x128f36`) tem swizzle que `Layout::tile` nao enderaca
  (`victory-formats/src/texture.rs` `walk`, `!self.addressable()`), e a leitura de volta inteira daquele quadro e
  abandonada. Candidato forte para "mancha preta na agua" (item 7).
- 29 avisos "pipeline creation method not implemented" (estado de objetos de ray tracing; esperado, ignorar).
- 0 avisos "mesh shader outputs pass 32 KiB" -> MESH_LINK do fork nao e necessario hoje.

## 1. Lista priorizada

Legenda de ganho: CPU/VRAM/ARTEFATO. "Chave" = variavel de ambiente. Caminhos do fork: `F=victory-nvidia-8gb\crates`,
nosso: `O=codec-d--cool_fox\crates`.

### 1. MWAITX_SLEEP: espera dormindo em vez de girar (CPU, i5-9400F 6c/6t)  [prioridade maxima]
- Fork: `F\victory-loader\src\console_insn.rs` linhas ~114-131 (`sleeps()`, `spin_us()`), ~178-210
  (`sleep_on_monitor()`), `emulate()` ~470-492 (ramos Monitorx/Mwaitx); `F\victory-gpu\src\fence.rs` (`wakes()`).
- Nosso: `O\victory-loader\src\console_insn.rs` `patches_waits()` (l.49), `wait_backoff()` (l.60), `back_off()` (l.82),
  `wait_patch()` (l.99), ramo `Monitorx | Mwaitx` em `emulate` (~l.450). O `fence::set` do nosso **ja** faz
  `WakeByAddressAll` incondicional (`O\victory-gpu\src\fence.rs:169-173`), entao so falta o lado do loader.
- O que faz: o titulo espera fences com `monitorx`/`mwaitx` (instrucoes AMD que o Intel nao tem). Hoje o nosso loader
  troca `mwaitx` por `pause` (patch) = a thread **gira a 100% o tempo todo** (o proprio comentario nosso admite:
  "spins at full speed, and on six cores such threads take the cores of the ones that have work"). O fork guarda o
  endereco do `monitorx` (rax/rsi) e, apos 50 us de espera, faz `WaitOnAddress(addr, &visto, 8, 1 ms)`; o fence que
  avanca acorda a thread. Isso explica "CPU 100% com GPU esperando": parte dos 6 nucleos estao girando.
- Ganho esperado: libera nucleos para submit/gravacao; nao ha numero medido no fork (so a analise de 140.000
  excecoes/s por thread). Pode ser o maior ganho de CPU real num 6c/6t. Risco medio: espera de ate 1 ms para
  acordadas que nao vem de fence (filas de job); logica toda em excecao (vectored handler).
- **Controle sem codigo, testar primeiro**: `VICTORY_WAIT_BACKOFF=1` (pause+SwitchToThread) e depois `=2` (+sleep
  100 us). Ja existe no nosso, esta DESLIGADO e nao aparece no Play-Freak.cmd. Compare FPS e uso de CPU.
- Chave: `VICTORY_MWAITX_SLEEP=1` (+ `VICTORY_MWAITX_SPIN_US=50`).
- Trecho para portar (adaptado ao nosso `emulate`):
```rust
// console_insn.rs
pub fn sleeps() -> bool { static ON: OnceLock<bool>=OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_MWAITX_SLEEP").is_some_and(|v| v=="1")) }
thread_local!{ static MONITOR: Cell<(usize,u64)> = const{Cell::new((0,0))};
               static WATCHED: Cell<usize> = const{Cell::new(0)};
               static SPUN: Cell<(u64,u64)> = const{Cell::new((0,0))}; } // (inicio_us, ultimo_us)
fn sleep_on_monitor() -> bool {            // false = continuar girando
    let (addr,_) = MONITOR.with(Cell::get);
    if addr==0 || addr%8!=0 { return false }
    /* atualizar SPUN como back_off(); se (agora-inicio) < spin_us() { return false } */
    if WATCHED.with(Cell::get)!=addr { if !readable(addr,8){return false}; WATCHED.with(|w| w.set(addr)); }
    let seen = unsafe{ std::ptr::read_volatile(addr as *const u64) };
    unsafe{ WaitOnAddress(addr as *const _, (&raw const seen).cast(), 8, 1) };
    true
}
// patches_waits(): ... && !sleeps()        // nao remendar monitorx/mwaitx quando dorme
// ramo Monitorx:  MONITOR.with(|m| m.set((ctx.Rax as usize, ctx.Rsi)));   // sem NOP-patch
// ramo Mwaitx:    if !(sleeps() && sleep_on_monitor()) { std::hint::spin_loop() }
```
  (windows-sys: feature `Win32_System_Threading` ja usada; `WaitOnAddress` esta nessa feature.)

### 2. WAVE_PAIRS: forma "pareada" de wave64 em host wave32 (ARTEFATO, shaders descartados)
- Fork: `F\victory-shader\src\emit\mod.rs` `emit_any` (~l.427-455), `paired()` (~l.871-907), `pairs_on()`;
  `emit\lower.rs` `with_paired_lanes` (l.754-770), `paired_inst` (l.4999), `paired_cross` (l.5061), `paired_shape`
  (l.1956), `paired_section_inst` (l.1721) e ~49 pontos com "paired"; `structure.rs` `paired_masks` (l.426-451, 849);
  `emit\wave.rs`, `ir.rs` (+403 linhas), `emit\float64.rs`, `emit\idiom.rs`, `wave64_tests.rs` (+668).
  Commit-fonte: **26600c6** ("wave64 programs in a paired form on 32-lane hosts ... 230 more programs pass").
- Nosso: `O\victory-shader\src\emit\mod.rs` `emit()` (l.445-720: formas "local"/"widen"/"exchange"; `supported()` l.667
  devolve exatamente o erro que aparece no nosso log: "no wave32 lowering for this wave64 program").
- O que faz: cada onda de console (64 lanes) roda numa onda host de 32, cada thread com 2 lanes (n e n+32);
  branches por lane viram branches da onda inteira com EXEC como guarda; ler lane, permutar, mascaras e reducoes
  usam as duas metades. E tentada **por ultimo**, so para programa que hoje nenhuma forma aceita (28 programas no
  fork) e antes das formas aproximadas (36 programas passam a ser exatos).
- Ganho esperado: some o aviso dos 6 hashes acima; draws/dispatches que hoje sao descartados voltam. Nao da para
  prever quais manchas somem. Risco ALTO: ~1000+ linhas espalhadas num `lower.rs` que ja divergiu (nosso 13.598
  linhas vs 11.663 do fork), invalida o cache de shaders, bug = imagem errada so naqueles programas.
  A politica "ultimo recurso, so onde hoje falha" limita o dano (nao muda programa que ja traduz).
- Chave: `VICTORY_WAVE_PAIRS=0` desliga (no fork liga por padrao). Diagnostico que ja temos: `VICTORY_WAVE_WHY=1`
  imprime `WAVE64-RETRY ...` por forma tentada (rode uma vez para ver POR QUE os 6 falham antes de portar).
- Sugestao de execucao: portar em branch separado, so `paired()` + `with_paired_lanes` + os helpers, atras de
  `VICTORY_WAVE_PAIRS=1` desligado, e conferir com `victory translate --validate` (ferramenta nossa) que os 6
  hashes passam e os demais continuam identicos.

### 3. SEND_CHANGED (= COPY_CHANGED do fork) e CARD_WINDOWS_MB: so ligar, sem portar (CPU / GPU espera)
- Nosso ja tem as duas: `O\victory-gpu\src\shadow.rs:2053-2089` (`VICTORY_SEND_CHANGED=1`, equivalente ao
  `copy_changed()` do fork, `F\...\shadow.rs:1964`) e `shadow.rs:447-467` (`VICTORY_CARD_WINDOWS_MB`, default 0).
  Nenhuma esta no Play-Freak.cmd.
- Por que: o maior pedaco da CPU no nosso log e `copies 36.5 ms 43 MB`. SEND_CHANGED manda so os dwords que mudaram
  (o fork cita ~78 MB/quadro a menos atravessando o PCIe e 13-20 ms de GPU). CARD_WINDOWS_MB poe a copia das
  "windows" (vertices/indices/constantes do alocador do titulo, ~3,5 GB na RAM compartilhada no nosso log: "PC's
  shared 4793 MB in use") na VRAM: draws deixam de ler pela PCIe. O fork recomenda 2048 com CARD_BUFFERS_MB=1024.
- Risco: SEND_CHANGED = correcao se o titulo escreveu o mesmo valor por cima (documentado, "nao ha como saber");
  CARD_WINDOWS_MB consome VRAM (so entra "enquanto 1/5 do budget esta livre", o proprio codigo protege texturas).
  Para 8 GB teste 1024, nao 2048 (budget 6931, uso 5965).
- Chaves: `VICTORY_SEND_CHANGED=1`, `VICTORY_CARD_WINDOWS_MB=1024`. Medir `copies` e `copying back` do F3/log.

### 4. Build sem `diagnostics` para jogar (CPU)
- O Play-Freak.cmd roda `target\diag\freak.exe` = `--profile diag --features diagnostics`. Ha 533 pontos
  `cfg(feature="diagnostics")` em victory-gpu/hle/loader (ex.: `fence::set` chama `timeline::told`, `pace::reached`;
  medidores por quadro). O fork joga com `cargo build --release --bin victory` (scripts\play-nvidia-8gb.ps1).
- Ganho: pequeno a medio e gratuito (tirar medidores do caminho quente). Risco: perde linhas de diagnostico do log
  (as linhas `fps/ms` e do F3 sao `tracing` normal; nao verificado se o painel F3 depende do `diagnostics`).
  Faca A/B: `cargo build --locked --release -p victory` (nao mexa no diag) e aponte `runner` do .cmd.

### 5. CARD_QUEUE: `card_dirty` sem varrer todas as copias (CPU, submit thread)
- Fork: `F\victory-gpu\src\shadow.rs` commit **11924ce** (`CARD_QUEUE`, `note_carded`, `Card.queued: AtomicBool`).
- Nosso: `O\victory-gpu\src\shadow.rs:628-657` `card_dirty()` ainda faz `CARDED.retain(...)` com `weak.upgrade()`
  em TODA copia no cartao a cada submissao (so pula barato via `c.touched`).
- Ganho: o fork mediu 352-370 ms/10 s da thread de submit com 3.540 copias (MIN_KB=1); com o nosso
  `CARD_BUFFERS_MIN_KB=1024` ha bem menos copias, entao o ganho e pequeno; o contador "N copies no cartao" no log
  diz se vale (`carded` em `card_stats()[7]`). Risco baixo (60 linhas). Sem chave (puro).
- Trecho (essencial):
```rust
static CARDED: Mutex<BTreeMap<usize, Weak<Shadow>>> = ...;      // era Vec<Weak<Shadow>>
static CARD_QUEUE: Mutex<Vec<usize>> = Mutex::new(Vec::new());
struct Card { ..., queued: AtomicBool }                          // novo campo
// onde o 1o range sujo entra em `dirty` (fim de Shadow::note_dirty, fork l.3220):
if !card.queued.swap(true, AcqRel) { CARD_QUEUE.lock().unwrap().push(self as *const _ as usize); }
pub(crate) fn card_dirty(sent_as: u64) -> Vec<..> {
    let queued = std::mem::take(&mut *CARD_QUEUE.lock().unwrap());
    for at in queued { let Some(s)=CARDED.lock().unwrap().get(&at).and_then(Weak::upgrade) else{continue};
        let ranges = { let mut d=c.dirty.lock().unwrap(); c.queued.store(false,Release); take(&mut *d) /* + sent.* */ };
        if !ranges.is_empty(){ out.push((s, joined(ranges))); } }
    out }
```

### 6. HEAP_WORKER: upload de texturas "picked by index" em thread propria (CPU, caminho critico)
- Fork: `F\victory-gpu\src\heap_worker.rs` (288 linhas) + ganchos `descriptor.rs` (+15) e `descriptor\host.rs` (+59);
  commit **233a65f**; so liga com `VICTORY_LATE_WAIT` (nos ja usamos 3).
- Nosso: nao existe; o passe equivalente roda na thread que grava a primeira lista (`O\victory-gpu\src\draw.rs`
  `heap_textures`, e `texture\ahead.rs` com `VICTORY_UPLOAD_AHEAD=1`).
- O que faz: com backlog, o passe (pergunta o que esta mapeado, cria textura host, staging, grava a copia) leva ate
  250 ms/quadro na thread de gravacao; no worker, as threads do titulo nao esperam. Uploads vao em listas host
  proprias executadas antes da proxima submissao tardia.
- Ganho: incerto e o autor pos "numbers in the PR" sem numeros. Num 6c/6t saturado, mover trabalho de thread nao
  reduz CPU total, so tira da thread critica. Risco medio-alto (concorrencia, ~350 linhas). Deixe para depois de 1, 3, 4.
- Chave: `VICTORY_HEAP_WORKER=1`.

### 7. Manchas na agua: texback com tipo que nao "tila" (ARTEFATO)  [achado nosso, nao esta no fork]
- Nosso: `O\victory-gpu\src\texback.rs` `kinds()` (default `256x256f41,256x256f16,64x64f16,128x128f36`, ligado por
  padrao: `Ok("1") | Err(_)` -> diferente do fork, que e desligado por padrao e `-Water` liga) e `land()`: se
  `layout.tile()` falha, o `return` abandona a leitura de volta inteira e deixa so um `warn` com `Once`.
  Origem do erro: `O\victory-formats\src\texture.rs` `walk()` -> `!self.addressable()` -> `Error::Unsupported`.
- O fork usa a mesma `texback.rs` (diff so nos 3 pontos de default), entao nao ha correcao la; o que o fork acrescenta
  e `04df435` (ticket de alocacao/fence por leitura), que **ja temos** (`track/remapped/replaced/released`).
- Acao proposta (dentro do nosso codigo): no `warn`, incluir `?back.layout.desc` + w/h/format do kind para saber QUAL
  dos 4 tipos falha; depois remover o tipo da lista (`VICTORY_TEXTURE_BACK=256x256f41,64x64f16,128x128f36`, por
  exemplo) ou estender o swizzle em victory-formats. Sem porte do fork; risco baixo.
- Chave: `VICTORY_TEXTURE_BACK=<lista>` (0 = nenhum).

### 8. TEXTURE_DROP_MIPS (VRAM; so se "lack of room" voltar)
- Fork: `F\victory-gpu\src\resource.rs` `drop_levels` (l.1311), `dropped` (1335), `host_subresource` (1346),
  `readback_subresource` (1364), `shift_levels` (1379), criacao (2347), views (3154); `texture.rs` `staging_layout(layout,
  drop)` (l.302, 1610, 1686); `list.rs` `unlike(dst,src,mapped)` (893) e mapeamento de subresource em copias
  (1018, 1104-1150, 1333); `descriptor\host.rs` `shift_view_levels` (2347, 3103). Commits 610/830ca05.
- Nosso: nao tem; o analogo e `VICTORY_TEXTURE_MAX` (`O\victory-gpu\src\resource.rs:1269` `over_cap`) que **fecha o
  jogo**. O nosso usa a infraestrutura `host.base`/`held_only` (so texturas "placed", 1 slice, ~`base_level`
  l.1294), o fork usa `drop_levels` independente de placement e inclui arrays/cubos (>= 5 mips, lado >= 512,
  2D que o titulo preenche) e ensina as copias a trabalhar nivel a nivel.
- O que faz: omite os N maiores mips (cada nivel = 1/4 dos bytes). O fork mediu num 8 GB 15.000->6.000 texturas
  esperando e 430->210 ms/quadro. **No nosso log hoje nao ha falta de VRAM** (0 passes sem room, 1 GB de folga) e a
  resolucao interna ja e 0.667 de 720p, entao o ganho agora e menor; perde nitidez de perto.
- Risco ALTO (~400 linhas em 5 arquivos). Faca so se o log voltar a mostrar "passes that made none for lack of room" > 0.
- Chave: `VICTORY_TEXTURE_DROP_MIPS=1` ou `2` (max 4).

### 9. LEVELS_ON_DEMAND (texturas sem perder qualidade; so env)
- Fork: `F\victory-gpu\src\tiles.rs:81` commit **69a8a3e** passou a LIGAR por padrao em adaptador "tiled resources
  tier 2" (`=0` desliga). Nosso `O\victory-gpu\src\tiles.rs:81` esta identico exceto pelo default (desligado, so `=1`).
  O comentario do Play-Freak.cmd diz que "deixava objetos sem textura/pretos" (teste antigo); o README do fork diz que
  rodou no cartao com 3,1 GB de memoria nao alocada e sem perda de device apos os fixes do PR #747 (que ja temos:
  a26859f).
- Efeito colateral nosso: `held_only()` (`O\...\resource.rs:~140`) fica falso com tiles ligado (desliga HELD_LEVELS).
- So vale retestar se a VRAM apertar; hoje nao aperta. Chave: `VICTORY_LEVELS_ON_DEMAND=1`. Risco: o relato antigo de
  objetos pretos; teste isolado.

### 10. Guardas de copia para texturas com base de nivel (hipotese para o crash do TEXTURE_MAX)
- Fork: `F\victory-gpu\src\list.rs` `unlike()` (893-915) + mapeamento `host_subresource` nas copias
  (CopyTextureRegion ~1104-1150, CopyResource ~933). Nosso: `O\victory-gpu\src\list.rs:901` `unlike(dst, src)` so
  olha `stands_in`; **nenhum** tratamento de `host.base > 0` (grep em list.rs: zero).
- Hipotese (NAO verificada): copias com uma textura cuja copia host perdeu os maiores niveis (`host.base`) usam
  subresource/tamanho do titulo e o D3D12 rejeita (0x887A0001 = DXGI_ERROR_INVALID_CALL no codigo do SKILL).
  Pode ser a causa de `TEXTURE_MAX` fechar o jogo. Correcao minima:
```rust
fn unlike(dst: This, src: This) -> bool {
    if crate::resource::host_base(src) > 0 || crate::resource::host_base(dst) > 0 { /* warn once */ return true; } // pular
    ...  // resto igual
}
```
  (`host_base` seria um getter de `Made.base`; 1 slice => host_mip = mip - base, descartar se mip < base.)
- Risco baixo; so faz sentido se for tentar religar TEXTURE_MAX.

### 11. INDIRECT_GATHER / INDIRECT_WINDOW_DRAWS / CLAMP_WAITS=0 / ALIAS_ONCE (GPU, baixa prioridade)
- Fork: `draw.rs` `gathers()` (l.259) + `indirect.rs` (+296) + `host.rs` (+128) commit 465b94f (GATHER);
  `draw.rs:3212` `draw_ends_window` (INDIRECT_WINDOW_DRAWS); `indirect.rs:517` `clamp_waits()` (commit 830ca05,
  12 linhas: tira 2 UAV barriers globais em volta de cada clamp); `texture.rs:234` `alias_once()` (commit eb0d648).
- Nosso: `O\victory-gpu\src\indirect.rs:524-549` (os mesmos 2 `uav_barrier()` no clamp), `draw.rs:298-341`
  (`INDIRECT_WINDOW=1` ja ligado no nosso .cmd). Gather/alias nao existem.
- Ganho: reduz tempo de GPU (fork: GATHER 10,3 fps; ALIAS_ONCE 26-31 ms de GPU por quadro numa 4050). O nosso log
  tem GPU ociosa, entao **nao ajuda o gargalo**. CLAMP_WAITS=0 remove barreiras de leitura-apos-escrita: pode dar
  argumento de draw indireto velho = geometria errada; nao recomendado sem necessidade.
- Chaves: `VICTORY_INDIRECT_GATHER=1`, `VICTORY_INDIRECT_WINDOW_DRAWS=1`, `VICTORY_CLAMP_WAITS=0`, `VICTORY_ALIAS_ONCE=1`.

### 12. MESH_LINK (so se o aviso aparecer)
- Fork: `F\victory-shader\src\emit\link.rs` (204 linhas), `container.rs` (+139), `mod.rs link_mesh`, `pipeline\host.rs`
  (+71). Nosso: `O\victory-shader\src\emit\lower.rs:4684-4701` recusa mesh shader >32 KiB ("a mesh shader whose
  outputs pass the host's 32 KiB"). No `ultimo.log` esse aviso aparece **0 vezes**, entao nao e prioridade
  (71 programas de pedestre/veiculo/prop com fogo/respingo/decal no fork). Chave: `VICTORY_MESH_LINK=0` desliga.

### 13. Variaveis de 8 GB: ver secao 2 abaixo (nada a portar; so valores).

## 2. Conjunto de variaveis do fork para 8 GB x nosso Play-Freak.cmd

O fork nao tem um .cmd: so `scripts\play-nvidia-8gb.ps1`, que faz `Remove-Item Env:VICTORY_*` e roda `victory.exe` de
`target\release` (sem diagnostics), com:

| Fork (ps1) | No nosso codigo? | No nosso Play-Freak.cmd | Comentario |
|---|---|---|---|
| `VICTORY_RESOLUTION=1920x1080` (teto de escada) | nao (nosso: `DISPLAY_MODE`, `RENDER_SCALE`, `WINDOW_MAX`) | 1280x720 + 0.667 | nosso ja e mais leve |
| `VICTORY_TEXTURE_DROP_MIPS=2` | nao | `TEXTURE_MAX=0` (quebrado) | item 8 |
| `VICTORY_COPY_PLAIN=1` | nao; equivalente `VICTORY_SAFE_COPY` (safecopy.rs), ligado por padrao | padrao | descartar |
| `VICTORY_INDIRECT_GATHER=1` | nao | - | item 11 |
| `VICTORY_HEAP_WORKER=1` | nao | - | item 6 |
| `VICTORY_ALIAS_ONCE=1` | nao | - | item 11 |
| `VICTORY_JOIN_PARTS=1` | sim (`host.rs:3165`, contagem) | `8` | ok (nosso e mais agressivo) |
| `VICTORY_BACK_OWN_VIEW=1` | nao (fork: "picture to be checked") | - | descartar |
| `VICTORY_INDIRECT_WINDOW_DRAWS=1` | nao | `INDIRECT_WINDOW=1` | item 11 |
| `VICTORY_GUARD_HOLES_FRAME=1` | nao; equivalente `VICTORY_KNOWN_HOLES` (padrao ligado) | padrao | descartar |
| `VICTORY_COPY_CHANGED=1` | equivalente `VICTORY_SEND_CHANGED=1` | **ausente** | item 3, testar |
| `VICTORY_CARD_WINDOWS_MB=2048` | sim (`shadow.rs:447`) | **ausente (0)** | item 3, testar 1024 |
| `VICTORY_CARD_BUFFERS_MB=1024` | sim | `1536` (medido pelo autor fxceless) | manter; 1024 so se VRAM apertar |
| `VICTORY_CLAMP_WAITS=0` | nao | - | item 11 (nao recomendo) |
| `VICTORY_WIDE_MERGE=1` | sim (`host.rs:2174`) | ausente | usa mais threads; 6c/6t saturado: nao |
| `VICTORY_RELAY_OWN_QUEUE=1` | **variavel morta** nos dois (nao e lida em lugar nenhum) | - | ignorar |
| `VICTORY_TEXTURE_BACK=1` (-Water) | sim, **ligado por padrao no nosso** | padrao (4 tipos) | item 7 |
| (fork NAO usa) LATE_WAIT/RELAY | sim | `LATE_WAIT=3`, `RELAY=2` | manter |

Adicionar ao teste (so ambiente): `VICTORY_WAIT_BACKOFF=1|2`, `VICTORY_SEND_CHANGED=1`, `VICTORY_CARD_WINDOWS_MB=1024`.

## 3. Descartado / ja temos (nao portar)

- Overlay e marca: `overlay.rs`, `over.rs`, `pixels.rs`, `fpsbox` auto-hide, titulo "soldsawn 8GB", README/ps1; `ffx.rs`
  (stub de FidelityFX/FSR; usuario nao quer DLSS/FG); `VICTORY_BORDERLESS`/`WINDOW_PERCENT` (lifecycle.rs).
- Ja temos e melhor: lock-free `HostHeap::mirror` (nosso `quick_mirror`/`made.lock(index)` em shards), `VIEWS` RwLock
  (nosso `descriptor.rs:924`), Thin LTO (nosso tambem tem `codegen-units = 1`), `COPY_PLAIN` (nosso `safecopy.rs`),
  `GUARD_HOLES_FRAME` (nosso `KNOWN_HOLES`, `watch.rs:1063`), piso de textura = 1/3 do budget (nosso
  `texture_floor_bytes` = budget/4, `resource.rs:1680`), `host_blend` com logic-op (nosso `pipeline/host.rs:129`),
  `find_or_exact` (nosso `view_home`), pool de staging (`STAGING_POOL`; nosso `pool.rs`), `KEPT_RANGES`
  (nosso sweep em `let_go_idle`, sem varrer a cada unmap), propagacao de device-loss na `queue2` (nosso nao tem queue2),
  `texback` (#999) e ticket 04df435, `CLZERO_LOOP15` (nosso `patch_clzero`), `VICTORY_AMBIENT`/`TINT` (nosso
  `ambient.rs` 627 linhas e bem maior).
- Nao serve para i5-9400F 6c/6t: dstorage com pool = nucleos fisicos (logical == physical aqui), `keep_on_fast_cores`/
  `FAST_CORES`/`DISK_CORES` (hibrido P/E), `MWAITX_PATCH` (nos ja remendamos para `pause`; o item 1 e a versao que dorme).
- Experimentos do fork com risco de artefato ou mais threads: `SKIP_WC_BACK`/`SKIP_WC_COMPARE` (o proprio autor:
  "EXPERIMENT, expect artifacts"), `WIDE_COMPARE`, `REFRESH_COMPARE`, `VIEW_RECHECK`, `REFRESH_ONCE`, `VIEW_KNOWN`,
  `ASYNC_PRESENT`, `QUEUE2`, `SPREAD`, `WINDOW_JUMP`, `BVH_HOLD` ("picture loses its indirect light").
- xmem `REMAP_LEAN`/`REMAP_BATCH`/`XMEM_PERSISTENT_VIEW`: o nosso `xmem.rs` ja tem `map_aliases` agrupado
  (`side_by_side`, `GROUP`) e o `title_memory_remapping()` por chamada; portar o do fork exigiria reescrever.
- `INPLACE_SECTIONS`/section-heap windows (3c85889): ja temos `VICTORY_INPLACE` (inplace.rs, ate `place_part`), e o
  proprio fork o deixa desligado; o doc admite "tile mappings into such a heap REMOVE THE DEVICE".
- Pares float64/descriptor_data/idiom do 26600c6: o nosso `lower.rs` ja tem soma f64 por `makeDouble` (l.2190-2250),
  waterfall e `s_bfm`; so o `WAVE_PAIRS` (item 2) e o que falta de relevante.

## 4. Ordem de teste sugerida (uma mudanca por rodada; medir `ms/frame`, `preparing`, CPU no F3)

1. So ambiente: `VICTORY_WAIT_BACKOFF=1`, depois `=2` (item 1, controle).
2. So ambiente: `VICTORY_SEND_CHANGED=1`; depois `VICTORY_CARD_WINDOWS_MB=1024` (item 3).
3. Build `--release` sem diagnostics (item 4).
4. Se 1 mostrar ganho: portar `MWAITX_SLEEP` (item 1).
5. Rodar uma vez com `VICTORY_WAVE_WHY=1` e decidir sobre `WAVE_PAIRS` (item 2); ajustar `TEXTURE_BACK` (item 7).
6. CARD_QUEUE, HEAP_WORKER, DROP_MIPS: so se os numeros acima pedirem.
