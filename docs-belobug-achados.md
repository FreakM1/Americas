# Achados do fork Belobug (VIctory-Belobug-AMD) para o nosso codec-d--cool_fox

Analise somente leitura (nada foi compilado nem executado; o fork e fonte nao confiavel).
Comparacao feita com `diff -u --strip-trailing-cr` arquivo a arquivo em `crates\victory-gpu`,
`victory-shader`, `victory-hle`, `victory-loader`, `victory-formats`, mais listas de chaves
`VICTORY_*` de cada lado. Caminhos abaixo: "N:" = nosso (`codec-d--cool_fox\crates\...`),
"B:" = Belobug (`VIctory-Belobug-AMD\crates\...`).

## Leitura rapida do nosso log (logs\ultimo.log, cena pesada) para priorizar

- Thread que submete, por frame (mediana de 289 linhas "preparing per frame"):
  **35 ms nos "lists' steps"** (p90 150 ms; quase tudo e `refreshes`: ~7000-8000 refreshes por frame,
  ~87% "known to copy nothing"), **7.9 ms (p90 21 ms) "waiting for the heaps' records"** no fim,
  1.7 ms (p90 6.9; picos 23) "asking the write watch", ~4-5 ms snapshots.
- `recording per frame`: ~28.000 chamadas de lista = 177 ms somados nas threads de gravacao.
  O Belobug NAO tem nada melhor nessa parte (nosso list.rs/draw.rs ja tem IA_DEDUP, ENTRY_MEMO,
  TARGET_MEMO, ROOT_BIND_CACHE, LEAN_RECORD que ele nao tem). Ganho de CPU vem de outro lugar.
- "title memory read" como causa de espera: mediana 0, so picos (max 12 ms). Prioridade baixa.
- Os numeros de ganho abaixo sao os MEDIDOS PELO AUTOR na GPU AMD dele (RX 7900 XTX / 9070 XT,
  CPU de 8+ nucleos). Nao medimos nada aqui. Em 6c/6t sem HT o ganho de "tempo somado das threads"
  deve valer mais que o dele (as 6 estao saturadas), mas isso e hipotese.

Ordem dos itens: primeiro o que e barato e ataca as manchas; depois CPU por custo/beneficio.

---

## 1. Textura pequena colocada em multiplos de 4 KiB (candidata a manchas/pretos e ao "device removed")

- N: `victory-gpu\src\pool.rs`, `pool::texture()` linha ~514.
- B: `victory-gpu\src\pool.rs`, `pool::texture()` linha ~660, `small_placement()` linha ~108.
- O que faz: nosso codigo SEMPRE pede `D3D12_SMALL_RESOURCE_PLACEMENT_ALIGNMENT` (4 KiB) para texturas
  cujo mip 0 cabe em 64 KiB. O Belobug deixou isso DESLIGADO por padrao (chave `VICTORY_POOL_SMALL=1`
  religa) porque achou que todas as perdas de dispositivo com pool (runs steps-ab2, start-3, n08, n11,
  n15, play-1125-2107) foram page fault no primeiro byte de uma textura 256x256 BC, 7 niveis, colocada
  em offset multiplo de 4 KiB e nao de 64 KiB (offsets 0x406000, 0x3fe6000). A causa exata nao esta
  provada por ele; com 64 KiB nao ocorreu. Hipotese nossa (nao verificada): `VICTORY_TEXTURE_MAX`
  encolhe as texturas, quase todas passam a ser "pequenas" e caem nesse caminho, o que bate com o
  nosso registro de que TEXTURE_MAX "fecha o jogo (device removed 0x887A0001)". Textura lida em lugar
  errado tambem da preto/lixo.
- Ganho esperado: estabilidade (pode destravar `TEXTURAS=512`/`256`, menos VRAM e menos CPU de upload) e
  possivel fim de parte das manchas pretas em textura. CPU: nenhum.
- Risco: baixo no codigo (1 linha). Custo: ate 60 KiB de VRAM perdidos por textura pequena (8 GB: vigiar
  `lack of room`). Chave: `VICTORY_POOL_SMALL` (Belobug: 1 liga; default 0). Sugestao: copiar a chave
  igual, mas deixar nosso default em "desligado" (igual ao dele) e testar.
- Diff (N: pool.rs):
```diff
-    d.Alignment = u64::from(D3D12_SMALL_RESOURCE_PLACEMENT_ALIGNMENT);
+    d.Alignment = if small_placement() { u64::from(D3D12_SMALL_RESOURCE_PLACEMENT_ALIGNMENT) } else { 0 };
 ...
+fn small_placement() -> bool {
+    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
+    *ON.get_or_init(|| std::env::var_os("VICTORY_POOL_SMALL").is_some_and(|v| v != "0"))
+}
```
  (o `if info.Alignment != d.Alignment { d.Alignment = 0; ... }` logo abaixo continua valendo.)

## 2. `VICTORY_TEXTURE_LOOK_MS`: texturas esperando memoria sao revisitadas ate a cada 256 frames

- N: `victory-gpu\src\draw.rs` ~2817-2820 (`static PASSED`, `let most = (4000 / took).clamp(16, 256);`).
- B: `draw.rs` ~2350-2360 (uso), `look_ms()` e `frame_ms()` ~4663-4695.
- O que faz: o intervalo maximo entre duas olhadas num slot de textura cuja memoria ainda nao chegou
  (backoff 1,2,4... frames) e calculado por `4000 / ms desde a ultima passada`, e `took` e o tempo entre
  passadas de QUALQUER heap/lista (varias por frame), entao quase sempre cai no teto 256 frames. A 7-11 fps
  isso e 25-35 s com o slot mostrando cinza/preto. O Belobug mediu (`texlate`, run light-22): da ultima
  olhada que achou a memoria ausente ate o upload, metade < 0,5 s mas 9 em 10 < 32 s: a memoria ja tinha
  chegado muito antes. A chave conta o teto em MILISSEGUNDOS de relogio (frames = ms / media movel do frame).
- Ganho esperado: manchas pretas/cinza de textura somem muito mais cedo em baixo FPS. CPU: neutro.
- Risco: baixo (so muda a frequencia das olhadas; mais olhadas = um pouco mais de CPU na pass). Chave:
  `VICTORY_TEXTURE_LOOK_MS=<ms>` (Belobug: sem a chave = comportamento antigo). Valor para testar: 1500-2000.
- Diff:
```diff
-        let most = (4000 / took).clamp(16, 256);
+        let most = match look_ms() {
+            Some(ms) => (ms / frame_ms(frame, now)).clamp(1, 256),
+            None => (4000 / took).clamp(16, 256),
+        };
```
  + copiar de B: `fn look_ms() -> Option<u64>` (le a env, `filter(|&ms| ms > 0)`, OnceLock) e
  `fn frame_ms(frame: u64, now: u64) -> u64` (media movel 0.9/0.1 do ms por frame, `Mutex<(u64,u64,f64)>`,
  `clamp(1.0, 2000.0)`, minimo 1). O `texlate.rs` (5 KB, histogramas) e opcional (so estatistica).

## 3. PORT_2 DESCRIPTORS (o maior ganho de CPU da lista; ja estava na nossa fila como "por ultimo")

- B: `port_descriptors.rs` (735 linhas), `victory-loader\src\descriptor_sites.rs` (318 linhas),
  ganchos: `descriptor.rs` (`mark(handle)` ~l.153 em `mirror`; `adopt(start,count)` ~l.1753 ao criar heap
  de views placed+visible; `sync_heaps` ~l.426-581 usa `adopted/take/ask_due/asked/to_check/plan_parts/
  was_taken_in_check/missed`; `let_go` ~l.909), `watch.rs` ~l.3833 (`port_descriptors::faulted(at, rip)` no
  handler de falha), `victory-hle\src\host.rs` ~l.87 (`port_descriptors::import(name, ours)`: troca
  `memcpy`/`memmove` do jogo por versoes que marcam slots), `victory-hle\src\lib.rs`
  (`pub use victory_gpu::port_descriptors`), `apps\victory\src\run.rs` ~l.196-204 (chama
  `descriptor_sites::apply(...)` e `hooked(...)`), `victory-gpu\src\lib.rs` (`pub mod port_descriptors`),
  `victory-loader\src\lib.rs` (`pub mod descriptor_sites`).
- N: nao existe nada disso. Nosso `descriptor.rs::sync_heaps` (~l.320-490) varre as paginas alteradas.
- O que faz: o jogo preenche as tabelas de descritores do heap de views com 6 stores `vmovups [..], ymm0`
  em 2 funcoes (+0x4d9efd0 e +0x4eec8e0). O fork patcha esses 6 stores (desvio para stub que faz o store
  e marca 1 byte por slot e 1 por 128 slots), e o `sync_heaps` le so os slots marcados em vez das
  ~290 paginas / ~600.000 slots por frame (15-16 ms/frame da thread `victory-heap-sync`, 5-7 deles so
  perguntando ao write watch). Tem rede de seguranca: 16 paginas a cada 8 frames sao lidas inteiras e
  qualquer slot que nenhuma marca anunciou e refeito e contado (`VICTORY_PORT_DESCRIPTORS_CHECK`,
  `_EVERY`). Tambem marca copias via `memcpy/memmove` do proprio jogo.
- Ataca diretamente o nosso "14 ms waiting for the heaps' records" (mediana 7.9, p90 21) e libera
  CPU somada (as 6 threads estao a 100%).
- VERIFICADO por mim (leitura binaria de `game_scarlett_master.exe` da pasta do jogo, sem executar): os
  6 sites (`image+0x4d9f04f, 0x4d9f10d, 0x4d9f19c, 0x4eec95d, 0x4eeca08, 0x4eeca82`, todos em `.text`)
  tem EXATAMENTE os bytes esperados por `descriptor_sites::SITES` na nossa copia 1.0.2.1. O codigo ainda
  recusa (`Hooked::Differs`) qualquer site cujos bytes nao batam.
- Ganho esperado (autor): parte do "57-75 -> 45 ms" do README com portas 1+2+5+6+7; sozinho, a thread de
  heap-sync cai de ~15 ms para poucos ms e a espera da lane pelos "heaps' records" quase some.
- Risco: ALTO (patcha bytes do exe, desvio com stub, registra `memcpy`/`memmove` do jogo; stub errado
  corrompe descritores = imagem quebrada ou device removed). Nao depende da PORT_1 (que nos piorou a GPU).
  Chaves: `VICTORY_PORT_DESCRIPTORS=1` (+ `_CHECK=16`, `_EVERY=8`). Se algo quebrar: voltar a 0.
- Receita: copiar os 2 arquivos novos + registrar `mod`; aplicar os 7 ganchos acima. Nosso
  `descriptor.rs` ja difere (Priority, etc.); aplicar os ganchos a mao, nao com patch inteiro.

## 4. PORT_7 parte 1: pedir a rodada dos "heaps' records" ja no submit do jogo

- B: `port_journal.rs` (224 linhas), `descriptor.rs` ~l.270-340 (`begin_sync_heaps_after`, `round_after_now`,
  `round_mark`, `in_shader_heap`), `host.rs` ~l.5756 e ~l.5947 (`needed()` escolhe `begin_sync_heaps` ou
  `_after(mark)`), `host.rs` ~l.7648/7678/7712 (`prep_wrote()` depois de passos nossos que escrevem em
  heap de views), `queue\behind.rs` (164 linhas de diff: `Work::mark_now/mark_later/raises/marked`,
  `Entry.mark`, `State.floors`, ~l.514-535 e ~l.680).
- N: `descriptor.rs::begin_sync_heaps` (~l.210) so e chamado no "preparing"; a lane espera a rodada
  inteira depois (nosso "14.0 waiting for the heaps' records").
- O que faz: a rodada da thread de heap-sync e PEDIDA quando o jogo chama submit (a rodada roda enquanto a
  submissao espera na fila), e a lane espera por ela, ou por uma posterior se (a) uma espera da fila foi
  satisfeita em memoria desde entao ou (b) um passo nosso escreveu em memoria de heap.
- Ganho (autor, com 1,2,5,6 ligadas): lane 42.9 -> 40.4 ms; frame -1.3 a -2.9 ms; espera da lane
  pelos records ~5 ms -> perto de 0.
- Risco: MEDIO (corretude depende de "a rodada comeca depois das escritas do jogo"; testes
  `a_round_is_one_that_begins_after_now` no `port_journal.rs`). Chave no fork: `VICTORY_PORT_JOURNAL=1`
  (liga as DUAS partes). Para portar so a parte 1, faca `port_journal::on()` ler uma chave propria
  (ex. `VICTORY_PORT_JOURNAL_HEAPS=1`) em vez de `watch::port_journal()`; a parte 2 (watch.rs em 64
  shards RwLock, ~500-700 linhas) fica para depois. Casa bem com o item 3 (ambos mexem em
  `descriptor.rs::sync_heaps` e na mesma thread).

## 5. PORT_6 so o "plan" (planejar `refresh_front` nas threads ao lado) — subconjunto barato do PORT_6

- N: `host.rs::Batch::refresh_front` (~l.8070), `front_spans` (~l.7811), `wide_refresh()` (~l.7707).
- B: `host.rs` ~l.8091 `WIDE_PLAN_STEPS = 4096`, `ListFront`, `list_front`, `fold_touches`, `join_keys`,
  `join_fronts`, `refresh_spans`, gate ~l.8476-8520; chave `watch::port_guard_plan()` (~l.1516).
- O que faz: quando a submissao tem >= 4096 passos e >= 2 listas, cada lista e "dobrada" (por copia:
  span dos refreshes antes da 1a escrita de shader) em paralelo via `shadow::wide_each`, e as dobras sao
  unidas em ordem (`join_fronts`), igual ao resultado sequencial (teste aleatorio
  `lists_folded_apart_and_joined_give_the_submissions_spans`). Antes: uma thread junta ~todos os passos do
  frame, "3-6 ms so nisso" (run guard-4). Tambem manda o `nothing_new` (olhar o diario por copia) para as
  threads ao lado a partir de 4 refreshes (`beside`). Nosso log: 35 ms/frame em "lists' steps",
  7000 de 8000 refreshes "known to copy nothing" => e exatamente esse caminho.
- Ganho: ate 3-6 ms na thread que submete (autor). Risco: baixo-medio (mesma semantica, com teste de
  equivalencia; trocar `crate::watch::port_guard_plan()` por chave nossa `VICTORY_PLAN_ASIDE`, default 0).
  Dependencia: `crate::shadow::wide_each` ja existe em N (shadow.rs ~l.1606).
- Gate no diff (B host.rs):
```rust
let steps: usize = runs.iter().map(|l| l.deferred().copies.len()).sum();
if plan_aside() && runs.len() >= 2 && steps >= WIDE_PLAN_STEPS {
    // list_front(&list.deferred().copies, textures) por lista em wide_each; depois
    let spans = join_fronts(&fronts, parts);
    self.refresh_spans(spans, due, planning);
    return;
}
```

## 6. PORT_6 completo: locks dos guards e "view memory nao se pergunta ao kernel"

- N: `watch.rs` (190 KB; `GUARDS: Mutex<Guards>`, `guards()`, `protect`, `cover`, `open`).
- B: `watch.rs` (+1850 linhas de diff): `GUARDS: RwLock<Guards>` (`guards_shared`), claims por bloco de
  64 KiB (`BUSY`, `Claims`), `guard_shared`, `protect_claimed`, `open_given`, `VIEWS` +
  `known_views`/`refused_as_view` (~l.1648, ~l.847), `Blocks(Bits)` no lugar de `BTreeMap`.
- O que faz: faltas de escrita (~350/frame) e refreshes protegendo faixas disputavam UM mutex
  (450 esperas, 58-62 ms/frame somados, "title threads 29 ms -> ~2 ms"); com RwLock + claim por bloco so
  espera quem mexe no mesmo bloco. Alem disso nao pergunta ao kernel sobre memoria de views (ele recusa;
  ~300 askings recusados por frame, depois refeitos "por metades"). Nosso log: "6.5 ms asking the write
  watch" nos picos, 56 askings recusados por frame.
- Ganho (autor): ~-2 ms por frame e muito tempo somado das threads do jogo. Risco: ALTO (reescrita de
  locking; deadlock/corrida corrompe memoria; ordem dos claims em ordem crescente e obrigatoria).
  Chave: `VICTORY_PORT_GUARD=1`. So depois dos itens 3-5 e com teste; `VICTORY_GUARD_HOT` ele mesmo mediu
  PIOR (45.6 -> 47.8 ms): nao portar.

## 7. `VICTORY_AMBIENT_SETTLE`: luz ambiente acompanha pelo relogio, nao por frame (manchas escuras persistentes)

- N: `ambient.rs` (shader de `cells[CELLS]` ~l.273; constantes `words[8] = 0.04f32.to_bits()` ~l.552;
  root signature `num32BitConstants=12` ~l.202).
- B: `ambient.rs` `settle()`, `follow(role)`, `frame_ms(role)`; shader com `jump`, `fresh`, `dt`;
  default LIGADO ("250,3").
- O que faz: a media lenta da luz em volta anda 0.04 do caminho por frame = ~25 frames; a 7-13 fps isso e
  2-4 s (no console a 30 fps, 0.8 s). Com a chave, anda a mesma fracao por SEGUNDO (constante de tempo
  250 ms) e uma mudanca maior que o fator `jump`=3 e adotada de uma vez (sala nova). O Belobug tambem
  limita (opcional, `fresh`) o que o resolve do jogo deixou logo apos um salto. Nosso `VICTORY_AMBIENT=0.8`
  usa esse substituto de luz indireta: as manchas escuras da luz indireta ficam muito mais tempo no ar em
  FPS baixo.
- Ganho: menos mancha escura/atraso de luz em 7-11 fps. CPU: nenhum. Risco: baixo-medio (muda constantes
  de root signature 12 -> 15 DWORDs e o HLSL; precisa recompilar o shader ambient; sem o `probe`/`stats`
  UAV `u3` do light probe, que e so depuracao: pode-se omitir).
- Diff essencial (ambient.rs):
```diff
-#define RS "RootConstants(num32BitConstants=12, b0), ..."
+#define RS "RootConstants(num32BitConstants=15, b0), ..."     // jump, fresh, dt
-    float follow; float most; float air; float unused;
+    float follow; float most; float air; uint probe; float jump; float fresh; float dt;
-    cells[CELLS] = float4(was.a > 0.0 ? lerp(was.rgb, now, follow) : now, 1.0);
+    float a = max(dot(now, LUMA), 1e-5), b = max(dot(was.rgb, LUMA), 1e-5);
+    bool jumped = jump > 0.0 && max(a / b, b / a) > jump;
+    float age = was.a > 0.0 && !jumped ? was.a + dt : 0.001;
+    cells[CELLS] = float4(was.a > 0.0 ? lerp(was.rgb, now, jumped ? 1.0 : follow) : now, age);
```
```diff
-    words[8] = 0.04f32.to_bits();
+    words[8] = follow(role).to_bits();   // 1.0 - exp(-frame_ms/250) quando settle() e Some
+    words[12] = settle().map_or(0.0, |s| s.jump).to_bits();
+    words[13] = settle().map_or(0.0, |s| s.fresh).to_bits();   // 0 = sem `bound`
+    words[14] = (frame_ms(role) / 1000.0).to_bits();
```
  Extra opcional (B, shader l.~406): `if (was.g < 0.5*min(was.r,was.b) && max(was.r,was.b) > 0.02) was = 0.0;`
  (descarta sondas "magenta" de memoria nao inicializada; comentario do autor diz AMD, nao sabemos se
  acontece em NVIDIA; inofensivo).

## 8. Bitmap `Queued` da fila de texturas do heap (lock da `TextureQueue` tomado por quase todo descritor)

- N: `descriptor\host.rs::HostHeap::tabled_in` (~l.2674) e `queue_texture` (~l.2703); `TextureQueue`
  (~l.1026, `slots: BTreeMap`, `.remove`/`.insert`).
- B: `descriptor\host.rs` `struct Queued` (~l.1015-1050), `TextureQueue::insert/take_out`, e os usos
  `self.queued.may(index)` em `tabled_in` (l.2587) e `queue_texture` (l.2625).
- O que faz: um bit por slot ("pode estar na fila"), alterado sob o lock da fila e lido sem ele. Dos
  ~50.000 descritores escritos/vistos por frame quase nenhum e textura, mas todos tomavam o lock da fila
  so para nao tirar nada: "12 ms por frame de espera" (run city1).
- Ganho: ate ~12 ms/frame de espera somada das threads de lista/heap (autor, cena de rua).
  Risco: baixo (so otimizacao de leitura; falso positivo so custa o lock; falso negativo seria bug:
  `set(true)` tem que ocorrer ANTES de a entrada ficar visivel, SeqCst). Sem chave (sempre ligado).
- Diff essencial:
```rust
pub(crate) struct Queued(Box<[AtomicU64]>);
impl Queued {
    fn new(slots: u32) -> Self { Queued((0..slots.div_ceil(64)).map(|_| AtomicU64::new(0)).collect()) }
    fn set(&self, slot: u32, there: bool) { /* fetch_or / fetch_and(!bit), SeqCst */ }
    fn may(&self, slot: u32) -> bool { self.0.get(slot as usize / 64).is_none_or(|w| w.load(SeqCst) >> (slot % 64) & 1 != 0) }
}
// TextureQueue: insert()/take_out() trocam slots.insert/remove e mantem `queued`
// tabled_in():      if tabled_out() && self.queued.may(index) { lock; take_out(index) }
// queue_texture():  if !(texture && !read_now) && !self.queued.may(index) { return; }  // antes do lock
```
  (o heap de samplers usa `Queued::new(0)` = vazio = "nao sabido" = sempre `may` verdadeiro.)

## 9. Trava por slot `Made`: 512 -> 16384 travas com hash multiplicativo

- N: `descriptor\host.rs::Made` (~l.133: `locks: [Mutex<()>; 512]`, `index % LOCKS`).
- B: mesmo arquivo ~l.90-115: `LOCKS = 1 << 14`, `index.wrapping_mul(0x9E37_79B1) as usize >> (32 - 14)`.
- O que faz: threads que percorrem partes do heap "em passo" caiam no mesmo lock por causa do modulo
  (2-4 ms por frame uma na frente da outra, run b5-small).
- Ganho: ~2-4 ms somados por frame. Risco: muito baixo (16384 Mutex<()> = ~128 KB por heap). Sem chave.
- Diff:
```diff
-    locks: [Mutex<()>; Self::LOCKS],
+    locks: Box<[Mutex<()>]>,
-    const LOCKS: usize = 512;
+    const LOCKS: usize = 1 << 14;
-        Made { keys, locks: [const { Mutex::new(()) }; Self::LOCKS] }
+        Made { keys, locks: (0..Self::LOCKS).map(|_| Mutex::new(())).collect() }
-        self.locks[index as usize % Self::LOCKS].lock()...
+        let lock = index.wrapping_mul(0x9E37_79B1) as usize >> (32 - 14);
+        self.locks[lock].lock()...
```

## 10. `VICTORY_SHOW_NEW_LATER` (default ligado no fork): textura nova so aparece no slot depois que as listas antigas rodaram

- N: `descriptor\host.rs` (caminho `make`, ~l.3150-3230 equivalente a B ~l.3350-3395), `pool.rs`.
- B: `descriptor\host.rs` `show_new_later()` ~l.355, `NEW_PENDING`, `NEW_LATER`, `begun_before(view)`
  ~l.381; `pool.rs` `UNSEEN`, `NEWEST_BEGUN`, `any_unseen()`, `begun_before(texture)` (~l.220-250, grava
  em `made_now`); `host.rs::submissions()` ja existe nos dois.
- O que faz: o slot de uma textura criada "agora" mudava na hora enquanto listas ja enviadas antes liam
  esse slot por indice: page fault no 1o byte da textura (TODAS as perdas de dispositivo com pool dele).
  Agora o slot mostra o que mostrava (ou a textura neutra) e troca pelo novo view quando todas as
  submissoes comecadas antes terminaram (`FLIPS`).
- Ganho: estabilidade (menos "device removed") e menos listras/lixo quando a textura muda no meio do
  frame; custo de CPU baixo (um HashSet com lock, so para texturas de pool recem-criadas).
  Risco: medio (mexe no caminho quente de `make`; interage com nossa logica de bake/`neutral()` e com
  `keep_shown`, que o fork usa junto com `room_lately()`). Chave: `VICTORY_SHOW_NEW_LATER=0` desliga.
  Provavelmente so precisamos disto se o item 1 nao resolver as perdas de dispositivo.

## 11. `read_by` de `host/place.rs` + `VICTORY_FILL_TITLE=2`: menos esperas "title memory read"

- N: `host\place.rs::read_by(runs, ranges)` (~l.113); `host.rs::fill_is_titles` (~l.2897) so aceita
  `VICTORY_FILL_TITLE=1`; chamador `host.rs` ~l.3117 (`place::read_by(runs, placed)`).
- B: `host\place.rs::read_by(runs, written)` (~l.112-160, `VICTORY_PLACED_READERS=0` volta ao antigo);
  `host.rs::fill_is_titles` com `mode 2` (so a 2a razao: `!landed_lately`), chamador ~l.3150-3175 passa
  `written`.
- O que faz: (a) `read_by` passa a considerar so leitores DEPOIS da copia colocada no lugar (um leitor
  antes dela quer o conteudo antigo e os passos rodam nessa ordem) e acumula faixas em ordem; (b) modo 2
  do FILL_TITLE evita bloquear fills pequenos. Medido (`=2` contra desligado): com threads do jogo
  submetendo, media 88.8 ms/frame contra 100.5; com `VICTORY_THIN=1` 60-71 contra 64-65 (dentro do ruido).
- No nosso log a espera "title memory read" tem mediana 0 e picos de 8-12 ms: ganho so nos picos.
  Risco: medio (ordem de leitores; corrupcao silenciosa se errar). Chave existente `VICTORY_FILL_TITLE`
  (ja temos o `=1`; o `=2` e novo). Teste barato antes de portar: ligar `VICTORY_FILL_TITLE=1` no .cmd.

## 12. `VICTORY_SYNC_FINE`: jobs menores na rodada dos heaps' records

- N: `descriptor.rs` constantes `SYNC_PAGES`, `SYNC_AT_A_TIME` (usadas ~l.331, 364, 370, 484).
- B: `descriptor.rs` `sync_jobs()` (~l.385-410): com `VICTORY_SYNC_FINE=1` usa `SYNC_PAGES_FINE = 2` e
  `SYNC_AT_A_TIME_FINE = 64`. Motivo: uma rodada para uma submissao acha ~12 paginas; com 8 por job eram
  2 jobs em 2 das 6 threads, enquanto a submissao esperava (2-3.4 ms por vez, run city4).
- Ganho: 1-2 ms na espera da lane (so vale a pena se o item 3 nao for portado; com o item 3 o numero de
  paginas despenca). Risco: muito baixo. Chave: `VICTORY_SYNC_FINE` (default 0 no fork).
- Diff: `let (pages_a_job, records_a_job) = sync_jobs();` e trocar os 4 usos das constantes.

## 13. Upload de textura no "prelude" (decidido no submit, apos o `refresh()`)

- N: `texture.rs::record_upload`/`texture()` (decide no momento de gravar a lista: `uploaded && !dirty` =>
  nao copia; o que o check do submit achar alterado so sobe na PROXIMA lista, "um frame atrasado").
- B: `texture.rs` `PreludeUpload`, `claim_upload` (swap atomico de `uploaded`/`dirty`),
  `finish_refresh`, `record`; `host.rs::HostList::prelude(&uploads)`, `run_deferred` devolve
  `Vec<(PreludeUpload, bool)>`, `Step::Texture(PreludeUpload)`.
- O que faz: o `CopyTextureRegion` para a textura do host e gravado no prelude no momento do submit,
  depois de `staging.refresh()`. "Zero frames de latencia" quando a memoria do jogo muda (inclui o anel de
  3 buffers do video Bink) e elimina a corrida com `VICTORY_JOIN_PARTS`/`THIN` (duas listas podiam subir a
  mesma textura ou nenhuma). Nosso caminho tem o atraso de 1 frame descrito acima e leituras nao atomicas
  de `uploaded`/`dirty`.
- Ganho: correcao (textura/video com 1 frame de atraso ou conteudo velho; possivel causa de algumas
  texturas "erradas"); CPU: tira um `ensure_state` + barrier por lista que amostra a textura.
  Risco: ALTO para nos: nosso fork removeu/alterou esse trecho por causa do bake sincrono
  (`BAKE_UPLOAD`, `flush_for_bake`, `execute_sync_internal`, `ahead::drain`, `Step::Plane` dos filmes),
  que o Belobug nao tem. Portar so se os itens 1, 2 e 10 nao resolverem as texturas.

## 14. Fluxo de trabalho: chave do cache de shaders por versao e painel sem `diagnostics`

- N: `shader_cache.rs` (chave = BLAKE3 das fontes do tradutor); `host.rs` ~l.3779
  `#[cfg(feature = "diagnostics")] mod panel; mod menu;`.
- B: `shader_cache.rs` chave por `victory_shader::TRANSLATOR_VERSION` + `FORMAT` (entradas de build
  anterior sao servidas e contadas; `VICTORY_SHADER_FRESH=1` retraduz; `VICTORY_SHADER_KEY=source` volta
  ao antigo) e `host.rs` (~l.3898 `mod panel;` SEM cfg; usa `#[cfg(not(diagnostics))] let record_ns = 0`).
- O que faz: (a) editar qualquer fonte do tradutor (portar PORT_5 em `lower.rs`/`shader.rs`) hoje
  invalida o cache inteiro e obriga a re-traduzir tudo ("16 GB de conjuntos de builds antigos" no
  relato dele); (b) o F3 funciona num build sem `diagnostics`, entao da para jogar com
  `cargo build --release -p victory` (sem `--features diagnostics`), sem os relogios por chamada de lista
  e contadores (`copystat::recorded` em `list.rs::with_state`, ~28.000 chamadas/frame; nossa
  `VICTORY_LEAN_RECORD=1` ja corta isso no build diag).
- Ganho: tempo de iteracao e um pouco de CPU por frame (nao medido). Risco: baixo-medio (a) exige
  disciplina de subir `TRANSLATOR_VERSION` a cada mudanca que mude saida; (b) `panel.rs`/`menu.rs` nosso
  menu F1 depende de `diagnostics`, precisa verificar se compila sem.

## 15. Menores / opcionais

- `shadow.rs::merge_under_writes` do fork junta TODAS as runs das paginas e chama
  `card_changed_runs` UMA vez por faixa (nosso chama por pagina, travando `card.dirty` varias vezes)
  e reserva (`dirty.reserve(most)`). Ganho pequeno (190.000 runs em 400 paginas num relato).
- `VICTORY_UNDER_FUSED`: o codigo de `word_runs_put`/`merge_page_under_writes` e IDENTICO nos dois
  lados (comparei funcao a funcao); o fork o liga por padrao e nao relata camisa quadriculada.
  Logo a causa do nosso defeito deve estar em outro ponto nosso (ex.: `crate::watch::lost("what shaders
  wrote", ...)` que so existe aqui, ou nas outras mudancas de `shadow.rs`). Nao e item de porte, mas vale
  re-testar o UNDER_FUSED depois dos itens 3-5 antes de descartar de vez.
- Tradutor de shaders (`victory-shader\src\emit\lower.rs`, `ir.rs`): o fork traduz MAIS programas
  (segunda tentativa com "operacoes de mascara sobre numeros" `with_mask_ops_on_numbers`, `lane_uniform`
  com ponto fixo e `wave_tid`, regioes LDS que so levantam flags `VICTORY_LDS_FLAGS`, early-out
  `s_cbranch_execnz` sobre salto longo, phi escalar de um valor so, consulta de nivel `image_get_lod`
  sem fatia de array). Pode reduzir `dropped N without a host pipeline` (hoje 103 pipelines distintos
  descartados no log), mas e LINHAGEM AMD/wave64: nosso `lower.rs` tem coisas que o fork nao tem
  (`ticket`/contador de grupo da NVIDIA 854f57f, NAN_SCRUB, BVH_MISS) e os dois divergiram. Alto risco
  de regressao visual; so como pesquisa dirigida (pegar 1 commit de cada vez e rodar
  `translate --validate`).

---

## Descartados (ja temos, so AMD, ou nao serve)

- Ja temos: RETIRED em 16 partes (`VICTORY_RETIRED_SHARDS`), SPANS_QUICK, SYNC_IN_PLACE, PORT_1, PORT_5
  CBV, SKIP_BIG (so nosso), RECYCLE_DEFERRED, IA_DEDUP, ENTRY_MEMO, TARGET_MEMO, ROOT_BIND_CACHE,
  `keep_shown`, RAW_VIEW_CLAMP, BC7_ROTATION (o nosso e mais novo), residency (temos versao propria e
  `critical_commit`), WaitOnAddress nas fences (so nosso).
- So AMD / hardware que nao e o nosso: `VICTORY_CACHE_CORES` (X3D), `VICTORY_LANE_CORE` (reserva 1 de 6
  nucleos: pioraria o i5-9400F), `COMPILER_GUARD`/`warm-bad.txt` (crash do compilador da AMD),
  `create_preferred_device`, FidelityFX/FSR (`fidelityfx.rs`, `external.rs`, `VICTORY_FSR_4K`,
  `VICTORY_UPSCALER`), filtro de sonda magenta (a rigor so AMD), `VICTORY_D3D12_ADAPTER`.
- Frame generation / ritmo de frame: `VICTORY_FRAME_INTERVAL_MS`, `frame_rate.rs` (so mexe no limitador
  do jogo; e irrelevante a 7-11 fps).
- Desligados por padrao no proprio fork e sem ganho comprovado: `VICTORY_JOIN_BARRIERS` (`host\rec.rs`:
  2.4 de 79.5 ms em um replay, mas poe um Mutex em todo `Deref` da lista), `VICTORY_UP_QUEUE` (`upq.rs`),
  `VICTORY_ASK_NORESET`, `VICTORY_ASK_SPREAD`, `VICTORY_GUARD_HOT` (mediu pior),
  `VICTORY_TEXTURE_STORE` (autor mediu ~8 ms/frame a MAIS), `VICTORY_LIGHT_PROBE` (CSV de depuracao),
  `VICTORY_WINDOW_BUDGET_MB` (so RAM), `VICTORY_POOL_SMALL=1` (e o item 1 ao contrario).
- `INDIRECT_REST`: o fork liga por padrao o que nos deixamos desligado de proposito (nosso default 0 e
  o certo); nao copiar.
- Menu/painel/mouse/Xbox KBM: nosso `menu.rs` ja existe; o fork nao tem equivalente do F1.
- `METER_THREAD`: tira ~3 ms por segundo (30 ms a cada 5 s) do thread que apresenta so quando as linhas
  de estatistica estao ligadas; nao muda FPS medio.

## Ordem de execucao sugerida (um escritor so, uma porta por vez)

1. Itens 1 e 2 (cada um e meia dúzia de linhas, desligaveis por chave): testar manchas de textura e
   `TEXTURAS=256/512`.
2. Itens 9 e 8 (sem chave, locais em `descriptor\host.rs`): ganho de lock somado.
3. Item 7 (luz ambiente por relogio) em paralelo se as manchas escuras de luz persistirem.
4. Item 3 (PORT_2), depois item 4 (PORT_7 parte 1), depois item 5 (plan). Medir "waiting for the
   heaps' records" e "lists' steps" no log antes/depois (nossa mediana: 7.9 ms e 35 ms).
5. Itens 6, 10, 11, 13 so se sobrar problema concreto no log.
