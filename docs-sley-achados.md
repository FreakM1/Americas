# Achados do fork "victory-sley-fork" (Spaghetih, nvidia-fsr) para o nosso freak

Fonte: `victory-sley-fork\` (clone raso, so leitura; nada foi compilado nem executado la). Comparado com `codec-d--cool_fox\`
(crates victory-gpu, victory-hle, victory-loader, victory-shader, victory-formats, Cargo.toml). Data: 27/11/2026.

Legenda de ganho: **[medido]** = numero do proprio autor do fork (RTX 4070 Ti + i7-13700KF, nao o nosso PC); **[log]** = numero
do nosso `logs\ultimo.log`; **[estimativa]** = palpite meu, NAO medido. O i5-9400F tem 6 nucleos/6 threads e ja esta a 100%:
mover trabalho para outras threads (paralelizar) quase nao ajuda; so ajuda o que REDUZ o trabalho total ou encurta a thread
de submissao ("victory-submit", ~42 ms user + 7 kernel por quadro no nosso log).

## 0. Onde o tempo vai (nosso log, cena pesada, ~9 fps = 111 ms/quadro)

- 87 ms "preparing": listas 53 ms (refreshes 39.9 ms em 41 flushes, 5567 de 6522 "known to copy nothing"), 6,5 ms perguntando ao write watch,
  4,0 snapshots, 6,7 copias no cartao, 14,0 ms no fim **esperando os registros dos heaps** ("waiting for the heaps' records").
- "copying back" 24,8 ms (outras amostras 35-48 ms).
- 20 410 refreshes/quadro (15,7 GB varridos, 8,4 GB comparados "unchanged"); so **85 copias de buffers no cartao (739 MB)**.
- 39,0 ms (todas as threads) esperando "title memory to hold still"; guards 136 esperas = 31,95 ms (todas as threads).
- Passada dos heaps: 16,9 ms slots + 11,0 texturas; listas: 27-35k chamadas traduzidas em ~228 ms (todas as threads); reset de listas 28,8 ms.
- PORT_CBV ligado nao faz nada aqui: "0 tables read in place; 9323 not in place; 0 slots with a raw twin".
- WARN unico: `texback: a texture copied back could not be tiled e=Unsupported` (leitura de volta da textura de altura da agua falha).
- WARN repetido: `a texture picked by index changed after its upload with nothing to tell of it` (changed=14..17).

## 1. Achados de CONFIGURACAO (sem portar codigo) - fazer primeiro

Estas pesam mais que qualquer porta de codigo, segundo o README do proprio fork (medido nele):

| # | Interruptor | Hoje no Play-Freak.cmd | O que o fork mediu / faz | Acao sugerida |
|---|---|---|---|---|
| C1 | `VICTORY_CARD_BUFFERS_MIN_KB` + `VICTORY_CARD_BUFFERS_MB` | 1024 / 1536 (so 85 copias no cartao) | **[medido]** MIN_KB=64 + MB=2048: 14,5 e 13,7 fps sem, **20,1 e 20,4** com; "copying back" 23 -> 10 ms; sem isso ~180 MB/quadro eram copiados e comparados na CPU. O fork tem 3 440 copias / 980 MB no cartao. | Testar 64 ou 256 com MB=1024..1536. CUIDADO: VRAM nossa 8 GB, 5965/6931 MB ja usados [log]; piora "lack of room". Medir "copying back" e "passes that made none for lack of room". Se ligar, o item 9 (card_dirty com lista) passa a valer. |
| C2 | `PATCH_CBV` (`VICTORY_PORT_CBV`) | 1 | Fork: "places nothing on this card" (view heap do cartao e 1 000 000 < 2^22) e README do launcher: "on 8 GB NVIDIA cards PORT_CBV=1 can drop road surfaces"; nosso log confirma 0 uso. Candidato a causa de "manchas pretas" em estrada/textura. | Desligar (0). Refaz o cache de shaders uma vez (chave de cache inclui o CBV). |
| C3 | `VICTORY_WAIT_BACKOFF` | nao definido (off) | JA EXISTE no nosso codigo (nao esta no fork): os loops `mwaitx` do titulo viram `pause` puro e giram a 100% em 6 nucleos, tirando nucleo de quem tem trabalho. | Testar `1` (e `2`). Pode explicar "CPU 100% nos 6 nucleos" com GPU esperando. |
| C4 | `VICTORY_TEXTURE_NO_WAIT` | 0 | Fork README: `=0` e o que tira "pele pixelada/ruidosa"; o launcher dele diz 1 mas o README medido usa 0. Nosso 39 ms "hold still" e soma de threads. | Manter 0. So testar 1 isoladamente se quiser trocar artefato por CPU. |
| C5 | `VICTORY_TEXTURE_GUARD` | nao definido | Fork usa `0` ("o write guard perde escritas do titulo: pele e moldura do telefone leem lixo ... custa CPU"). | Se ver pele/moldura com lixo, `0`; custa CPU. |
| C6 | `VICTORY_LEVELS_ON_DEMAND` | off (deixava objetos pretos) | Fork liga (=1) em ambos os launchers e README ("3,1 GB do cartao nao alocados para niveis que o titulo nao tem"; 2,2-3,0 GB). Tem as correcoes dos itens 2/3 abaixo. | So depois de portar o item 2. |
| C7 | `VICTORY_LIBRARY_STORE_LATER` | nao definido | Fork liga (=1). So existe no fork (item 15). | Depois do item 15. |
| C8 | `CONSOLA` | series-s | Launcher do fork: "em placa de 8 GB series-s derruba as malhas de cabeca/pele (rostos so olhos e dentes); series-x desenha" - mas o README medido dele usa series-s 720p. Conflito. | Se aparecer rosto sem pele, testar series-x (voce ja tem esse teste pendente). |

## 2. LISTA PRIORIZADA de portes de codigo (maximo 15)

Convencao: "NOSSA" = `codec-d--cool_fox\crates\...`; "FORK" = `victory-sley-fork\crates\...`. Todo porte deve nascer atras de interruptor
(regra 4 do victory-port); sugestao de nome em "Chave". Ordem = melhor (evidencia x ganho / risco) primeiro.

---
### P1. Leitura de volta da textura de altura da agua (XOR 64KB_R_X) - consertar o WARN "Unsupported"
- **Arquivos.** FORK `victory-formats/src/texture.rs` (struct `RenderPipeConfig`, `Layout::configure_render_xor`, ramo em `offset()` e `tile/detile`,
  teste `render_xor_water_matches_both_consoles_with_padded_rows`) + FORK `victory-gpu/src/resource.rs::title_texture` (commit `d9f3ea6`).
  NOSSA: os mesmos dois arquivos; `title_texture` (resource.rs:3001) devolve o layout mesmo nao enderecavel, e `texback.rs:234` falha em `layout.tile(...)`.
- **O que faz.** A textura 256x256 R32_FLOAT `SW_64KB_R_X` (altura da agua, lida pela CPU para fisica de barco) so tem a equacao XOR dos
  dois consoles (Series S = pipes 8/packers 4; X = 32/8). Sem ela, nosso freak grava a copia GPU->CPU, espera, e descobre que nao sabe re-tilar:
  falha toda vez (WARN uma vez no log). Com o porte: tila de verdade, e para layouts nao suportados `title_texture` devolve `None` (nem grava a copia).
- **Ganho.** Corrige agua/barco que dependem desse dado; corta um readback inutil por quadro (parte dos 24-48 ms "copying back" [log] - nao sei quanto). [estimativa]
- **Risco.** Baixo: funcao pura com teste dourado (digest FNV dos dois consoles); so muda quando format==R32_FLOAT, endereco multiplo de 64 KiB.
- **Chave.** `VICTORY_WATER_XOR=0` desliga (criar; padrao ligado).
- **Diff (condensado).**
```diff
--- formats/src/texture.rs
+use std::borrow::Cow;   // (so se portar tambem o P7; para o P1 nao precisa)
 struct Layout { ...
     pattern: &'static SwizzlePattern,
+    render_xor: Option<RenderPipeConfig>,
 }
+#[derive(Debug, Clone, Copy, PartialEq, Eq)]
+pub enum RenderPipeConfig { Pipes8Packers4, Pipes32Packers8 }
+const fn render_axis(bits: [u16; 8]) -> [u16; 256] { /* XOR dos bits X0..X7 / Y0..Y7 */ }
+impl RenderPipeConfig { fn offset(self, x: usize, y: usize) -> usize {
+    static S: [[u16;256];2] = [render_axis([4,8,0x40,0x800,0x200,0x2400,0x4100,0x8000]),
+                               render_axis([0x10,0x20,0x80,0x1000,0x300,0x400,0x8100,0x4000])];
+    static X: [[u16;256];2] = [render_axis([4,8,0x40,0x2000,0x200,0x800,0x1400,0x8100]),
+                               render_axis([0x10,0x20,0x80,0x4000,0x300,0x400,0x8800,0x100])];
+    let axes = match self { Self::Pipes8Packers4 => &S, Self::Pipes32Packers8 => &X };
+    ((y / 128) * 2 + x / 128) * 65536 + usize::from(axes[0][x] ^ axes[1][y]) } }
+impl Layout { pub fn configure_render_xor(&mut self, c: RenderPipeConfig) {
+    let d = &self.desc;
+    if d.dimension == Dimension::Tex2d && d.swizzle == Swizzle::SW_64KB_R_X
+       && (d.width, d.height, d.depth, d.mips) == (256, 256, 1, 1)
+       && (d.element_bytes, d.block, d.samples) == (4, 1, 1)
+       && self.block == [128, 128, 1] && self.size == 256*256*4 { self.render_xor = Some(c); } } }
 pub fn addressable(&self) -> bool {
-    self.desc.swizzle == Swizzle::LINEAR || !self.pattern[0].is_empty()
+    self.desc.swizzle == Swizzle::LINEAR || !self.pattern[0].is_empty() || self.render_xor.is_some()
 }
 // em offset():  if let Some(c) = self.render_xor { return Ok(c.offset(x as usize, y as usize) as u64); }
 // em tile/detile (antes do loop de linhas):
+if let Some(c) = self.render_xor {
+    for y in 0..256 { for x in (0..256).step_by(4) {
+        copy_run::<DETILE>(src, dst, c.offset(x, y), y * row_pitch + 4 * x, 16); } }
+    return Ok(());
+}
 // os dois construtores de Layout: acrescentar `render_xor: None`.
--- gpu/src/resource.rs  (title_texture)
-    let [plane] = &t.planes[..] else { return None; };
-    Some((plane.layout.clone(), r.data() as usize, t.size as usize))
+    let [mut plane]: [_; 1] = t.planes.try_into().ok()?;
+    let at = r.data() as usize;
+    if r.desc.format == 41 /*R32_FLOAT*/ && at.is_multiple_of(65536) {
+        use victory_formats::texture::RenderPipeConfig::*;
+        plane.layout.configure_render_xor(match crate::console::current() {
+            crate::console::Console::SeriesS => Pipes8Packers4, crate::console::Console::SeriesX => Pipes32Packers8 });
+    }
+    if !plane.layout.addressable() { /* warn once */ return None; }
+    Some((plane.layout, at, t.size as usize))
```
  Nota: `t.planes.try_into()` precisa de `planes` ser `Vec`/array por valor; ajustar conforme o tipo em `texture_layout`.

---
### P2. Textura esparsa (LEVELS_ON_DEMAND): refresh antes de mapear tiles + preenchimento da 1a carga
- **Arquivos.** FORK `host.rs` (novo `Step::TextureReady`, `HostList::defer_texture_ready`, ramo em `run_deferred`, `blocked_by`), `host/card_steps.rs::does_of`,
  `texture.rs` (`upload_from` usa `defer_texture_ready`; em `Staging::refresh` a condicao `fill_unlocked() || self.on_demand`),
  `resource.rs` (`streamed_mip_levels`, e `if !reserved && fills(desc)...` no pool) - commit `6ad1eff`. NOSSA: mesmos (host.rs:2478 `enum Step`, texture.rs:865-875 e ~1497).
- **O que faz.** Com `LEVELS_ON_DEMAND=1` a textura so aloca no cartao os niveis que o titulo tem. O upload esparso consome a mascara de niveis
  "held" do staging; sem esperar o refresh dessa submissao, mapeava tiles com a mascara da submissao ANTERIOR e a 1a carga nao preenchia as paginas
  mapeadas (zeros = **textura/objeto preto**, exatamente o motivo de voce ter desligado). Tambem faz o pool de texturas committed nao roubar o pedido reservado.
- **Ganho.** Estrutural para 8 GB: o fork mede 2,2-3,0 GB de VRAM a menos [medido pelo autor da v. fxceless]; nosso log mostra 3 379 slots esperando memoria e
  "23 905 MB de memoria do titulo inteira" vs 1 374 MB no cartao. Menos "lack of room" => menos re-uploads (CPU). [estimativa]
- **Risco.** Medio (toca barreiras de upload). Dividir: **etapa A** = so `TextureReady` + `|| self.on_demand` (host.rs/texture.rs, ~25 linhas); **etapa B** = `streamed_mip_levels` + `!reserved` (resource.rs, estende o esparso a texturas por endereco). Testar A com LEVELS_ON_DEMAND=1 antes de B.
- **Chave.** `VICTORY_LEVELS_ON_DEMAND=1` (ja existe); a correcao em si pode ir sem chave (so ativa nesse modo).
- **Diff (etapa A).**
```diff
--- host.rs
 enum Step { ...
     Texture(Arc<Staging>),
+    /// upload esparso consome a mascara de niveis neste refresh
+    TextureReady(Arc<Staging>),
 // blocked_by / does_of (card_steps.rs):
-Step::Texture(staging) =>
+Step::Texture(staging) | Step::TextureReady(staging) =>
 // HostList:
+pub(crate) fn defer_texture_ready(&self, s: Arc<Staging>) { self.deferred().copies.push(Step::TextureReady(s)); }
 // run_deferred, ao lado de Step::Texture:
+Step::TextureReady(staging) => {
+    batch.refresh_textures();
+    if batch.texture_due(staging) { staging.refresh(); }
+    continue;
+}
--- texture.rs
 // upload_from():
-list.defer_texture(staging.clone());
+list.defer_texture_ready(staging.clone());
 // Staging (leitura sem lock):
-} else if last.hash.is_none() && fill_unlocked() {
+} else if last.hash.is_none() && (fill_unlocked() || self.on_demand) {
```

---
### P3. Texturas de heap que mudam "em silencio" continuam sendo reverificadas
- **Arquivos.** FORK `descriptor/host.rs` (`struct TextureRecheck`, `TextureQueue::recheck/checked(index, write)`, `texture_slot_recheck/checked`) + `draw.rs`
  (`next_texture_recheck`, ~linhas 880 e 2868-2930) - commit `8c23f18`. NOSSA: `descriptor/host.rs:1019` (`checked: (u64,u64,u64,u8,u64)`), `:1931`; `draw.rs:894` (`RECHECK_FRAMES`), `:2891-2930`.
- **O que faz.** Hoje a textura "picked by index" e reverificada em 4, 12, 40, 120, 400 quadros e depois **para**. As que mudam sem aviso depois disso ficam velhas para
  sempre (nosso WARN "changed after its upload ... looks=3 changed=17" mostra exatamente esse tipo). O porte mantem a verificacao a cada 400 quadros para as que ja mudaram
  em-lugar, e liga o recheck ao `write` do descritor (reescrever o descritor cancela o recheck antigo; antes podia verificar a textura errada).
- **Ganho.** Corrige textura velha/preta que "nao atualiza" (artefato). CPU: +1 fingerprint de 48 KiB por textura mudada a cada 400 quadros (desprezivel). [estimativa]
- **Risco.** Baixo (~80 linhas, tem teste unitario; so tuplas viram struct).
- **Chave.** `VICTORY_HEAP_RECHECK_FOREVER=0` desliga (criar; padrao ligado).
- **Diff (nucleo).**
```diff
+#[derive(Clone, Copy, Default, PartialEq, Eq)]
+pub(crate) struct TextureRecheck { address: u64, bytes: u64, fingerprint: u64,
+    unchanged_looks: u8, uploaded: u64, changed_in_place: bool }
-checked: (u64, u64, u64, u8, u64),
+checked: TextureRecheck,
-fn checked(&self, index: u32) -> Option<(..)> { self.slots.get(&index).map(|w| w.checked).filter(|c| c.2 != 0) }
+fn checked(&self, index: u32, write: u64) -> Option<TextureRecheck> {
+    self.slots.get(&index).filter(|w| w.write == write && w.checked.fingerprint != 0).map(|w| w.checked) }
 // draw.rs
+fn next_texture_recheck(unchanged: u8, changed_in_place: bool) -> Option<(u8, u64)> {
+    let next = usize::from(unchanged) + 1;
+    if let Some(&wait) = RECHECK_FRAMES.get(next) { Some((next as u8, wait)) }
+    else { changed_in_place.then_some((unchanged, RECHECK_FRAMES[RECHECK_FRAMES.len() - 1])) } }
 // no ramo "fingerprint igual": usar next_texture_recheck(...) em vez de RECHECK_FRAMES.get(looks+1)
 // no ramo "mudou": changed_in_place = true; e passar o flag ao agendar o proximo recheck.
```

---
### P4. Nao criar view UAV tipada em formato que o host nao grava (remove o device no NVIDIA)
- **Arquivos.** FORK `descriptor/host.rs::fits` + `typed_store` (commit `32aceeb`). NOSSA: `descriptor/host.rs:4167 fits` (nao tem `typed_store`).
- **O que faz.** `B5G5R5A1_UNORM` etc. como UAV tipada **derruba o device** no NVIDIA ("device removed 0x887A0001"); a view fica nula e as escritas descartadas.
- **Ganho.** Estabilidade (evita um tipo de device removed). [estimativa]
- **Risco.** Baixo (~25 linhas, consulta `CheckFeatureSupport` com cache).
- **Chave.** Nenhuma necessaria (so recusa o que o driver ja recusaria com crash); se quiser: `VICTORY_TYPED_STORE_CHECK=0`.
- **Diff.**
```diff
 // em fits(), depois de calcular `own`/`view`/`typeless`:
+    let typed = if view == 0 || (!typeless && !castable.contains(&view)) { own } else { view };
+    if unordered && !(view == 0 && typeless) && !typed_store(typed) {
+        once!(view = typed, own, "an unordered view in a format the host cannot store");
+        return false;
+    }
+fn typed_store(format: u32) -> bool {   // cache Vec<(u32,bool)> em Mutex
+    let mut s = D3D12_FEATURE_DATA_FORMAT_SUPPORT { Format: DXGI_FORMAT(format as i32), ..Default::default() };
+    host().is_some_and(|h| unsafe { h.device.CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT,
+        (&raw mut s).cast(), size_of_val(&s) as u32) }.is_ok()
+        && s.Support1.0 & D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0 != 0)
+}
```

---
### P5. `CreateConstantBufferView` com desc nula escreve um CBV nulo (em vez de manter a view velha)
- **Arquivos.** FORK `descriptor.rs::create_cbv` (commit `3f858d0`). NOSSA: `descriptor.rs:~1360 create_cbv` (ignora desc nula).
- **O que faz.** D3D12 manda desc nula = CBV nulo. Nos deixamos o slot intocado, entao um draw le a **constante antiga** (cor/parametro errado, pode dar preto).
- **Ganho.** Correcao de artefato raro. **Risco.** Baixo-medio: confirmar que `View::Constant(0, 0)` e tratado em `descriptor/host.rs` (SPANS_QUICK, `constant_raw_at`) sem panico/slot invalido.
- **Chave.** `VICTORY_NULL_CBV=0` (criar) ou ligar direto.
- **Diff.**
```diff
-    if let Some([lo, hi, size, _]) = words(desc) {
-        let address = u64::from(lo) | u64::from(hi) << 32;
-        record(handle, View::Constant(address, size));
-    }
+    let view = match words(desc) {
+        Some([lo, hi, size, _]) => View::Constant(u64::from(lo) | u64::from(hi) << 32, size),
+        None => View::Constant(0, 0),
+    };
+    record(handle, view);
```

---
### P6. Porta 7, parte 1: o "round" dos registros dos heaps pedido no momento do submit
- **Arquivos.** FORK `port_journal.rs` (so a parte "heaps' records": `round_after`, `set_mark/needed/prep_wrote`, ~110 das 224 linhas), `descriptor.rs`
  (`begin_sync_heaps_after`, `round_after_now`, `round_mark`, `in_shader_heap`, linhas 271-340), `host.rs` (4 ganchos: ~6113, 6288, 7974, 8004, 8032), `queue/behind.rs`
  (`mark_now/mark_later/raises/marked`, `floors`, `Entry.mark`; 171 linhas de diff). Commit `8a31b96` (a parte do journal/watch.rs, 1097 linhas, NAO entra). NOSSA: `host.rs:5612 begin_sync_heaps()`, `descriptor.rs:206`, `queue/behind.rs`.
- **O que faz.** Hoje a thread de submissao pede a passada dos registros dos heaps (`victory-heap-sync`) so ao preparar e depois ESPERA por ela
  (nosso log: **14,0 ms/quadro** "at the end waiting for the heaps' records"; 9,9 ms "waited at the lists' close"). Com o porte, a passada e pedida quando o
  titulo faz o submit (enquanto a submissao espera na fila), com marca por fila (`floors`) para garantir que ela comece depois das escritas do titulo.
- **Ganho.** **[medido]** pelo autor: a espera da lane por esses registros caiu de 4,5-5,2 ms para ~0; nosso valor e 14 ms, entao pode ser maior (ou nao: parte e trabalho real). Encurta a thread critica; nao reduz CPU total.
- **Risco.** Medio (ordenacao/visibilidade de descritores; erro = textura/slot velho). Fork deixa a chave desligada por padrao.
- **Chave.** Criar `VICTORY_PORT_HEAPS=1` (no fork a chave e `VICTORY_PORT_JOURNAL`, que tambem liga o journal em partes; trocar `crate::watch::port_journal()` por um `port_heaps()` proprio em `port_journal.rs::on`, `behind.rs::mark_now/mark_later/raises`, `host.rs`).
- **Diff (esqueleto, ver FORK para o resto).**
```diff
 // host.rs, onde hoje: let heaps_synced = crate::descriptor::begin_sync_heaps();
+let heaps_on = crate::port_journal::on();
+let heaps_synced = match crate::port_journal::needed() {
+    0 => crate::descriptor::begin_sync_heaps(),
+    mark => crate::descriptor::begin_sync_heaps_after(mark),
+};
 // apos drop(heaps_synced): crate::port_journal::heaps_waited(elapsed_ns, heaps_on);
 // nos 3 pontos em que um passo nosso escreve titulo dentro de heap (copy_mapped em dst):
+if crate::descriptor::in_shader_heap(dst, len) { crate::port_journal::prep_wrote(); }
 // descriptor.rs
+pub(crate) fn begin_sync_heaps_after(mark: u64) -> SyncedHeaps { /* rounds.0 = rounds.0.max(mark); notify */ }
+pub(crate) fn round_after_now() -> u64 { /* port_journal::round_after(asked, done) */ }
+pub(crate) fn round_mark() -> u64 { rounds.0 + 1 }
 // queue/behind.rs: trait Work { fn mark_now()->u64; fn mark_later()->u64; fn raises(&self)->bool; fn marked(&mut self,u64); }
 //   Entry { .., mark }, State { .., floors: Vec<(usize,u64)> }; push(): mark = if what.iter().any(W::runs) { W::mark_now() } else { 0 }
 //   go(): entry.what.marked(mark.max(floor)); depois do go: port_journal::set_mark(0).
```

---
### P7. Reaproveitar "row runs" ao copiar mips tilados (detile/tile de textura)
- **Arquivos.** FORK `victory-formats/src/texture.rs` (`SwizzlePattern{axes,element_bytes,row_run,run_offsets}`, `Layout::row_runs`, `regular_row::<N,DETILE>`; commit `14f4bea`, bench em `examples/texture_copy_bench.rs`). NOSSA: `victory-formats/src/texture.rs` (arrays `pattern: [Vec<u32>;3]`, laco `let mut runs = Vec::new(); for x in 1..m.width` por chamada, ~linha 700-760).
- **O que faz.** Hoje, a cada `tile/detile` de mip, reconstroi a lista de runs contiguas varrendo todas as colunas. O porte calcula UMA vez por padrao (compartilhado por todos os mips/layouts) quantos elementos consecutivos cabem numa copia (8/16/32 bytes) e a tabela de offsets por tile; cada linha vira um laco de `chunks` de tamanho constante.
- **Ganho.** CPU na leitura/envio de texturas (staging fill, "Ten seconds at 1-7 fps entering a new area ... read, detiled and sent up" no README do fork). O autor nao publicou numero; [estimativa] 10-30% do tempo de detile. Nosso log mostra "textures 3-8 ms" por quadro em cena estavel, e segundos em cena nova.
- **Risco.** Baixo (funcao pura, 2 testes novos + os existentes; mexe no tipo `SwizzlePattern`, entao os `l.pattern[0]` viram `l.pattern.axes[0]` em 4-5 lugares e nos testes).
- **Chave.** `VICTORY_TEXTURE_ROW_RUNS=0` (criar, `OnceLock`) para voltar ao laco antigo.
- **Diff (nucleo).**
```diff
-type SwizzlePattern = [Vec<u32>; 3];
+struct SwizzlePattern { axes: [Vec<u32>;3], element_bytes: u32, row_run: u32, run_offsets: Vec<usize> }
 // na criacao do padrao (OnceLock):
+let columns = &axes[0]; let mut row_run = 1;
+while row_run < columns.len() && columns[row_run] == row_run as u32 * element_bytes { row_run *= 2; }
+let run_offsets = columns.iter().step_by(row_run).map(|&o| o as usize).collect();
 // em tile/detile:
-let mut runs = Vec::new(); if !linear { /* varre x */ }
+let regular = (!linear).then(|| self.row_runs(m)).flatten();   // Option<(bytes, Cow<[usize]>)>
+if let Some((run_bytes, offsets)) = &regular {
+    match *run_bytes { 8 => regular_row::<8,DETILE>(src,dst,tiled_row,linear_row,bytes,offsets),
+                       16 => regular_row::<16,DETILE>(..), 32 => regular_row::<32,DETILE>(..), _ => unreachable!() }
+    continue; }
 // regular_row: chunks[offset / N] <-> rows[i]; sobra (tail) por copy_run.
```

---
### P8. Planejar e olhar "nao copia nada" dos refreshes fora da thread de submissao
- **Arquivos.** FORK `host.rs`: `Batch::refresh_front` (linhas ~8070-8160 na NOSSA = 8756-8840 no FORK), `refresh_spans`, `list_front`, `fold_touches`, `join_keys`, `join_fronts`, `ListFront`, const `WIDE_PLAN_STEPS = 4096`, modulo de teste `front_tests` (commits `9f83fe9`, `bf1fb82`). NOSSA: `host.rs:8070 refresh_front` (so tem a versao serial com `front_spans`).
- **O que faz.** (a) A pergunta `Shadow::nothing_new` (anda pelas paginas do journal) e feita na thread de submissao quando ha <=256 spans: aqui **5 567 de 6 522** refreshes/quadro sao "known to copy nothing" [log]; o fork manda isso para as threads `wide` quando `spans+due >= 4`. (b) A montagem dos spans (por lista, dobrada com `fold_touches` e juntada em ordem por `join_keys`) tambem vai para as threads quando a submissao tem >= 4096 passos; o teste `lists_folded_apart_and_joined_give_the_submissions_spans` (3000 submissoes aleatorias) prova igualdade com `front_spans`.
- **Ganho.** **[medido]** autor: uma submissao/quadro gastava 2,9 ms montando + 3,9 ms nos spans, ate 6 ms so no "nothing_new" com 6 threads paradas. No nosso 6c/6t saturado o total de CPU nao cai; so a thread critica encurta (talvez 2-5 ms). [estimativa]
- **Risco.** Baixo-medio (a logica e pura e testada; mexe so em `refresh_front`). No fork esta atras de `port_guard_plan()` = `port_guard() && ...`; ao portar, **trocar por chave propria** (senao nunca liga).
- **Chave.** `VICTORY_FRONT_PLAN=1` (criar). Dica: comece so com (a), a linha `let many = ...`.
- **Diff (a, 1 linha) e (b).**
```diff
-        let many = spans.len() > FEW;
+        let many = spans.len() > FEW || (front_plan() && spans.len() + due.len() >= 4);
 // (a) tambem mover o bloco "known to copy nothing" para depois de `if !many`.
 // (b) no inicio de refresh_front:
+let steps: usize = runs.iter().map(|l| l.deferred().copies.len()).sum();
+if front_plan() && runs.len() >= 2 && steps >= WIDE_PLAN_STEPS {
+    /* cada lista -> list_front(&list.deferred().copies, wide_textures()) via crate::shadow::wide_each;
+       depois join_fronts(&fronts, parts) -> self.refresh_spans(spans, due, planning); return; }
 // copiar do FORK: list_front, fold_touches, join_keys, join_fronts, ListFront, front_tests e a fn refresh_spans (corpo do refresh atual).
```

---
### P9. `card_dirty` so olha as copias do cartao que foram tocadas (lista de tocados)
- **Arquivos.** FORK `shadow.rs` (`card_dirty`, `CARD_TOUCHED`, `CARDED_BY_ID`, `carded_note`, `card_touched_list()`; commits `2297c6a` + `5b98778`). NOSSA: `shadow.rs:628 card_dirty` (faz `carded.retain(...)` em TODAS as copias, 3 pontos de `CARDED.push` em :5319/:5525/:5629 e `card.touched.store(true)` em :4417).
- **O que faz.** Cada submissao (~17-40 por quadro) percorre todas as copias do cartao e faz `upgrade()` + `touched.swap(false)`. Com a lista, so as marcadas desde a ultima vez.
- **Ganho.** **[medido]** autor: 7,6% das amostras da thread de submissao com 3 400 copias ... mas depois ele mediu "13,8/16,2 fps com, 14,0/16,7 sem" = **sem ganho** (README). No nosso PC so ha 85 copias: **ganho ~0 hoje**; so vale se o item C1 (MIN_KB=64) for adotado.
- **Risco.** Baixo (toggled, lista mantida nos dois modos).
- **Chave.** `VICTORY_CARD_TOUCHED_LIST=1` (no fork, ligado por padrao; aqui: padrao 0).
- **Diff.** (ver `git show 2297c6a 5b98778 -- crates/victory-gpu/src/shadow.rs` no fork; a parte util e: )
```diff
+static CARDED_BY_ID: Mutex<BTreeMap<u64, Weak<Shadow>>> = ...;  static CARD_TOUCHED: Mutex<Vec<u64>> = ...;
+fn carded_note(s: &Arc<Shadow>) { CARDED.push(Arc::downgrade(s)); CARDED_BY_ID.insert(s.id, Arc::downgrade(s)); }   // troca os 3 CARDED.push
-card.touched.store(true, Ordering::Release);
+if !card.touched.swap(true, Ordering::AcqRel) { CARD_TOUCHED.lock().unwrap_or_else(|e| e.into_inner()).push(self.id); }
 // card_dirty: se lista ligada, take(CARD_TOUCHED) -> sort/dedup -> so essas; caso contrario o retain atual.
```

---
### P10. Estabilidade: segurar a textura do alias enquanto a copia a usa (use-after-free)
- **Arquivos.** FORK `object.rs::add_ref_alive`, `resource.rs` (`struct Held`, `hold()`, `alias_of -> Option<Held>`), `draw.rs:4739` (`source.get()`) - commit `94f35b7`/`28ebb28`. NOSSA: `resource.rs::alias_of` devolve ponteiro cru; `draw.rs:5007`.
- **O que faz.** `alias_of` pega o ponteiro sob o lock de `TARGETS_AT` e solta o lock; o titulo pode liberar a textura antes de `texture::alias` usa-la (heap UAF / copia da textura errada no mesmo endereco). Pode dar crash raro ou **textura errada** (artefato).
- **Ganho.** Estabilidade/artefato raro. **Risco.** Baixo (~80 linhas, tem teste).
- **Chave.** Nenhuma (correcao de ciclo de vida).
- **Diff.**
```diff
+pub(crate) fn add_ref_alive(this: This) -> bool {            // object.rs
+    unsafe { &*this }.refs.fetch_update(AcqRel, Acquire, |n| (n > 0).then(|| n + 1)).is_ok() }
+pub(crate) struct Held(This);  impl Drop for Held { fn drop(&mut self){ crate::object::release_boxed::<Resource>(self.0); } }
-pub(crate) fn alias_of(this: This) -> Option<This>
+pub(crate) fn alias_of(this: This) -> Option<Held>    // dentro do lock: add_ref_alive(other) -> Some(Held(other))
-    .is_some_and(|source| crate::texture::alias(list, *resource as This, source));
+    .is_some_and(|source| crate::texture::alias(list, *resource as This, source.get()));
```

---
### P11. Pacote de correcoes de shader (pequenas, mudam o cache de shaders)
- **Arquivos.** FORK `victory-shader/src/emit/lower.rs` (SDWA `sext`, `v_cvt_f32_u32` arredondado uma vez), `emit/wave.rs` (`f16_inline` em `v_add_f16`) - commits `e7a40a4`, `87ed9d3`, `13e600d`. NOSSA: `lower.rs:9365` (SDWA sem `sext`), `wave.rs` sem `f16_inline`, `v_cvt_f32_u32` junto com os outros.
- **O que faz.** (1) SDWA: um `-1` de 16 bits escrito com `dst_unused=sext` saia `0x0000FFFF` em vez de `0xFFFFFFFF`. (2) Constantes inline float (codigos 240-248) de `v_add_f16` num reducao wave32 eram lidas como bits f32 -> "identidade zero" falsa -> soma errada. (3) `uitofp` de 32 bits errava o arredondamento no WARP.
- **Ganho.** Valores errados em alguns shaders => possiveis manchas/cor errada. Sem ganho de CPU. [estimativa de impacto visual: incerto]
- **Risco.** Baixo cada um, mas **invalida o cache de shaders inteiro** (chave = codigo do tradutor): refaz tudo (minutos + aquecimento). Agrupar com outras mudancas de shader para pagar UMA vez.
- **Chave.** Nenhuma (correcoes); se quiser reversao, `VICTORY_SHADER_FIXES=0` (criar) nas 3 pontas.
- **Diff (SDWA, trecho em lower.rs).**
```diff
-            match (sd.dst_sel, sd.dst_unused) {
-                (4, 2) => {}  (5, 2) => high = true,  (4 | 6, _) => keep = false,  (5, _) => (high, keep) = (true, false),
+            match (sd.dst_sel, sd.dst_unused) {
+                (4, 2) => {}  (5, 2) => high = true,
+                (4, 1) => (keep, sext) = (false, true),          // novo: copia o bit 15 para cima
+                (4, 0) | (6, 0..=2) => keep = false,
+                (5, 0 | 1) => (high, keep) = (true, false),
+                _ => return Err("an SDWA destination of a 16-bit operation"),
+            } // + `let mut sext = false;` antes e aplicar a extensao de sinal na montagem final (ver FORK lower.rs:9779-9830)
 // wave.rs: let f16_inline = name == "v_add_f16";  Operand::Const(c @ 240..=248) if f16_inline =>
 //   Sym::K([0x3800,0xB800,0x3C00,0xBC00,0x4000,0xC000,0x4400,0xC400,0x3118][c-240])
 // lower.rs: "v_cvt_f32_u32" => { hi=a>>16, lo=a&0xFFFF; r = fmad(sitofp(hi), 65536.0, sitofp(lo)) }
```

---
### P12. `catch_unwind` na construcao de pipeline (um shader que da panico nao pendura a fila)
- **Arquivos.** FORK `pipeline/make.rs::Pending::make_with` (commit `744c09b`). NOSSA: `pipeline/make.rs:159 make()` usa `made.get_or_init(...)` sem `catch_unwind` (o log mostra `02384a60...` "dropped 1.0/frame": o Defrag, que panica o tradutor).
- **O que faz.** Panico dentro de `get_or_init` deixa a entrada incompleta e quem espera nunca acorda; com o fix, vira `None` (draw descartado) e a thread segue.
- **Ganho.** Evita travamento/espera longa (VICTORY_PIPELINE_WAIT_MS=10000 nosso agrava: quadros de 10 s). Verificar primeiro se o panico ja e capturado mais acima (`HostPipeline::new`); **nao confirmei**. **Risco.** Baixo. **Chave.** Nenhuma.
- **Diff.**
```diff
-    fn make(&self) { self.made.get_or_init(|| { let t=Instant::now(); let m=HostPipeline::new(..); note_time(..); m }); ... notify_all }
+    fn make(&self) { self.make_with(|| { ...mesmo corpo... }); }
+    fn make_with(&self, build: impl FnOnce() -> Option<HostPipeline>) {
+        self.made.get_or_init(|| match catch_unwind(AssertUnwindSafe(build)) {
+            Ok(p) => p, Err(_) => { tracing::warn!(shaders = ?self.shaders, "host pipeline build panicked"); None } });
+        /* notify_all como antes */ }
```

---
### P13. Frames de video decodificado: esvaziar o fluxo THIN antes de a copia terminar
- **Arquivos.** FORK `list/thin.rs` (`flush`, `flush_to`, `handed/translated`, `Recording::moved`), `list.rs::copy_texture_region` (`is_video_frame`), `resource.rs::is_video_frame`. NOSSA: `list/thin.rs` sem `flush`. (commit `8cc31ab`, README-cool_fox: "Synchronous flush for decoded video frame copies ... THIN=0/JOIN_PARTS=0 em NVIDIA").
- **O que faz.** Com THIN, a copia para o quadro de video (imagem cheia, 1 mip) e traduzida por outra thread; o titulo reescreve a origem no quadro seguinte e a lista le o quadro ANTERIOR (video "para e continua"). O fork espera a traducao so nesse caso.
- **Ganho.** Correcao de cutscene/video com THIN=1 (nosso .cmd usa THIN=1, JOIN_PARTS=8). Sem ganho de CPU. **Risco.** Baixo-medio (condvar; afeta so copias para quadros de video). **Chave.** Nenhuma ou `VICTORY_THIN_VIDEO_FLUSH=0`.
- **Diff (nucleo).**
```diff
 // Recording.inner: + handed: u64, translated: u64;  put(): inner.handed += 1;  apos traduzir um chunk: inner.translated += 1; self.moved.notify_all();
+fn flush(&mut self) { let Some(r) = self.recording.clone() else { return }; self.hand_over();
+    let upto = held(&r.inner).handed; r.flush_to(upto); }
+fn flush_to(&self, upto: u64) { let mut i = held(&self.inner); while i.translated < upto { i = self.moved.wait(i).unwrap_or_else(|e| e.into_inner()); } }
 // copy_texture_region, depois de front(this).put_with(COPY_TEXTURE, ...):
+if crate::resource::is_video_frame(unsafe { (*dst).resource } as This) { front(this).flush(); }
```

---
### P14. Biblioteca de pipelines: nao esperar o save para guardar o pipeline recem-criado
- **Arquivos.** FORK `pipeline/library.rs` (`stores_later`, `Later`, `store_or_defer`, `drain`, `store_later`, `save_every`; commit `4a028f3`). NOSSA: `pipeline/library.rs` (so `StorePipeline` sob `saving.read()`).
- **O que faz.** O save (arquivo da biblioteca, hoje 296 MB [log]) segura a biblioteca sozinha; um pipeline criado durante o save esperava para ser guardado. O fork **[medido]**: 270-660 s de uma corrida com quadros >200 ms "quase todos enquanto pipelines eram criados". Com `try_read` o pipeline sai na hora e e guardado no save seguinte.
- **Ganho.** Menos travadas ao criar pipelines (405 "being made"/quadro no nosso log). Nosso "last save wrote 0 MB" sugere que o save quase nao roda apos o aquecimento: ganho provavel pequeno. [estimativa]
- **Risco.** Baixo. **Chave.** `VICTORY_LIBRARY_STORE_LATER=1` (ja e a do fork; padrao off), mais `VICTORY_LIBRARY_SAVE_S`.
- **Diff.** Copiar o bloco `store_or_defer/drain/store_later` do commit; no `pipeline()`: `if stores_later() { store_or_defer(&library.saving, &LATER, Later(wide, pso.clone()), |l| store(library,&l.0,&l.1)); return Ok(pso); }`.

---
### P15. Pequenos: `VICTORY_WIDE_THREADS`, `VICTORY_AMBIENT_FILE`
- **WIDE_THREADS.** FORK `shadow.rs` (~1554): `wide_threads()` le `VICTORY_WIDE_THREADS` (1..16) em vez de so `n/4 clamp(2,6)`. NOSSA `shadow.rs:1503` = 2 threads no i5 (6/4=1 -> 2). Ganho: permite testar 1 ou 3. Risco nenhum. Diff:
```diff
-    std::thread::available_parallelism().map_or(4, |n| n.get() / 4).clamp(2, 6)
+    static T: OnceLock<usize> = OnceLock::new();
+    *T.get_or_init(|| std::env::var("VICTORY_WIDE_THREADS").ok().and_then(|v| v.trim().parse().ok())
+        .unwrap_or_else(|| available_parallelism().map_or(4, |n| n.get() / 4).clamp(2, 6)).clamp(1, 16))
```
  (manter o `wake` limitado que ja temos; o fork voltou a `notify_all`).
- **AMBIENT_FILE.** FORK `ambient.rs` (commit `376bdfa`): le a primeira linha de um arquivo 2x/s para ajustar `constant:0.70` com o jogo aberto, sem reiniciar. So comodidade para calibrar `LUZ_NIVEL`. Risco baixo.

---

## 3. O que JA temos (descartado) - nosso codigo esta a frente do fork nisto

`VICTORY_LEAN_RECORD` (sem cronometrar cada chamada de lista), `ENTRY_MEMO`/`TARGET_MEMO`/`IA_DEDUP`/`ROOT_BIND_CACHE` (draw.rs), `SPANS_QUICK`, `SYNC_IN_PLACE`
(+ `safecopy::changed`), `RETIRED_SHARDS`, `UNDER_FUSED`, `WAIT_BACKOFF`, `THREAD_TICKET`, `HELPER_PRIORITY`/`cores::Priority`, `wide_each` acordando so as threads necessarias,
`HOST_WRITTEN` com `AddressHash`, `RAW_VIEW_CLAMP`, `NAN_SCRUB`, `WATER_SKIP`, `SUN_FALLBACK`, `BVH_MISS`, `TEXTURE_MAX`, menu F1 (`menu.rs`), `OWN_UPSCALER/RENDER_SCALE`,
`CS_ScreenProbes_ActivateRays` ja pulado em `make.rs:99`, hair/rays tratados em `emit/mod.rs`, `VICTORY_BC7_ROTATION`, `tables_done` em `submit_split` (cool_fox #1320),
`read_unaligned` do stream de pipeline (#2301). thin LTO + `codegen-units = 1` tambem ja estao no nosso `Cargo.toml`.

## 4. O que NAO vale portar (com motivo)

- **Porta 6 (guards com lock compartilhado, `VICTORY_PORT_GUARD`, `watch.rs` +1982 linhas)**: ataca nossos 31,95 ms de espera em guards (todas as threads) e o fork a deixa DESLIGADA ("default renderer ports off", commit `dacddbf`; `GUARD_HOT` "pior"). Risco ALTO (deadlock/corrida = memoria corrompida). So como ultimo recurso, e depois de P6/P8 medidos. Nao e pre-requisito de P8 (basta trocar a chave).
- **Porta 7 parte 2 (journal em shards)**: mesma razao.
- **Porta RT (`port_rt.rs`, `rtstamps.rs`)**: espera por constant buffer atras de copia no lugar; "parte 1", desligada, so serve com PORT_CONSTANTS.
- **Wave32 (cascade, c36f9f4, ca7e21a, 3c1f8bd, 0da18ad, ebf9299; `emit/mod.rs` 6 356 linhas, `lower.rs` 27 823 linhas de diferenca)**: fazem 5 computes (volumetricos da agua, culling de arvores, coleta de triangulos, Defrag) traduzirem em GPU de 32 lanes. E ganho de GPU/visual, nossa GPU esta 44-64% ociosa; porte enorme e sem separacao limpa. Se um dia: so o Defrag (`CS_DefragHeap_ComputeRelocations`, hoje "dropped 1.0/frame") e as 2 passagens de agua.
- **Compartilhar snapshots de descritores entre estagios (8eb4f32)**: so corrige pressao de slots dinamicos; nosso log: 0 recusados.
- **Pool de readback de textura (67028e2)** e **fusao de comparacoes no cartao (f2dd450)**: poupam alocacoes/dispatches de GPU (nos: 73 compare passes, readbacks pequenos). Ganho de CPU desprezivel aqui.
- **ASK_NORESET / ASK_SPREAD** (watch): write watch total 6 ms/quadro todas as threads; chave off no fork, sem numero.
- **SUBMIT_CORE** (`cores.rs`): so para CPU hibrida P/E; o i5-9400F tem nucleos iguais (`fast_of` vazio) = no-op. O proprio autor mediu sem ganho.
- **Wine**: `f9d2da8` (placeholders sem `MemoryRegionInformationEx`), `PIPELINE_STACK` 256 MB (estouro so no vkd3d/Wine). Nao se aplicam ao Windows nativo.
- **Memoria** (`VICTORY_READ_KEEP_MB`, `STAGING_IDLE_MS`, `LIST_IDLE_TRIM_S`, `WINDOW_IDLE_MS`, `SCRATCH_SPARE_MB`, `SEND_SPARE_MB`, dstorage libera bytes comprimidos): reduzem RAM, nao CPU. Nosso log: 18,3 GB privados e so 6,3 GB livres no PC; se a RAM apertar, `STAGING_IDLE_MS` e `READ_KEEP_MB` sao os mais baratos (so env, ~30 linhas em `texture.rs`).
- **FidelityFX/FSR, tela cheia, FRAME_INTERVAL/TITLE_FPS, painel do fork**: fora do pedido (sem FSR/overlay/branding).

## 5. Perfil de compilacao (LTO etc.)

**Estado.** Nosso `Cargo.toml` raiz TEM:
```toml
[profile.release]
debug = "line-tables-only"
lto = "thin"
codegen-units = 1
[profile.diag]
inherits = "release"
```
(Foi acrescentado em 26/11 19:07, depois do `Cargo.toml.bak`; `target\diag\freak.exe` e de 27/11 18:31, entao ja foi compilado COM thin LTO + 1 codegen unit.) E identico ao
`[profile.release]/[profile.diag]` do fork (commit `6d813b4`, DoubleGhosty "enable thin LTO"). **Portanto o fork nao traz ganho de LTO que ja nao tenhamos.** `opt-level` e o padrao do release (3);
`rust-toolchain` 1.98.1 igual; sem `.cargo/config` com `RUSTFLAGS`. `target-nativo\` existe (`-C target-cpu=native`), mas `freak.exe` la e de 18:21 contra 18:31 do normal: **desatualizado** em relacao ao normal.

**O que o profile `diag` ainda poderia ganhar (nada disto e do fork; [estimativa], NAO medido):**
1. **Build sem a feature `diagnostics` para jogar** (`cargo build --release -p victory`, sem `--features diagnostics`). A `diagnostics` liga ~430 blocos so na crate de GPU: cronometro e 2 atomics por chamada de lista (28 mil/quadro),
   `copystat::range()` com `Mutex<HashMap>` por refresh (20 mil/quadro), o alocador global contador (`copystat.rs:429`), timeline e painel. Chute: 3-8% de CPU total. Custos: sem F3 nem as linhas de estatistica do log, e
   `VICTORY_SKIP_PIPELINES` (PULAR_PASSES) so existe com diagnostics (`pipeline.rs:511,527`); o fork removeu esse `cfg` em `f4164f8` (trocar `#[cfg(all(windows, feature = "diagnostics"))]` por `#[cfg(windows)]` em `parse_skip_hashes`, `skipped_shader`, `is_skipped`). Alternativa barata ja existente: `VICTORY_LEAN_RECORD=1` no build diag.
   Sugestao: dois botoes no `.cmd` (`MODO=medir` usa target\diag, `MODO=jogar` usa target\release).
2. **`-C target-cpu=native`** no build de jogar (i5-9400F = Coffee Lake, tem AVX2/BMI2, sem AVX-512). O codigo quente (hash, compare, copia) ja usa intrinsics AVX2 com deteccao em tempo de execucao e blake3/zlib-rs
   despacham sozinhos, entao o ganho esperado e pequeno (0-3%); recompilar o `target-nativo` depois de cada porta, senao fica velho.
3. **`lto = "fat"`** em vez de thin: normalmente +0-3% e link varias vezes mais lento; so se o build de jogar for raro.
4. **PGO** (`cargo-pgo`/`-Cprofile-generate`): costuma dar 5-15% em codigo de muitos ramos como o tradutor de listas, mas exige `llvm-profdata` e rodar o jogo para coletar; so se sobrar tempo.
5. **Alocador**: hoje e o `System` (HeapAlloc do Windows) embrulhado no contador. Trocar por `mimalloc` num build de jogar poderia aliviar contencao de heap entre as 6 threads (muitas alocacoes por lista/peca), mas e crate nova (muda `Cargo.lock`, compila C) e e idea MINHA, nao do fork; testar isolado.
6. **NAO** usar `panic = "abort"`: o codigo depende de `catch_unwind` (tradutor/pipeline/heap-sync).
7. Itens que ja estao certos: `debug = "line-tables-only"` nao custa em tempo de execucao; `codegen-units = 1` ja ligado.

## 6. Ordem de ataque sugerida (um escritor so, uma porta por vez)

1. Config: C1 (MIN_KB 64/256), C2 (PATCH_CBV=0), C3 (WAIT_BACKOFF=1) - uma de cada vez, comparando "ms/frame", "copying back" e "lack of room" no `ultimo.log`.
2. P1 (agua XOR) e P3 (rechecagem), P4, P5 - pequenos, atras de chave, sem tocar o cache de shaders.
3. P2 etapa A (+ LEVELS_ON_DEMAND=1) se a VRAM for o gargalo; P10.
4. P7 (formats) e P8(a); depois P6 se o "waiting for the heaps' records" continuar ~14 ms.
5. P11 junto com qualquer outra mudanca de shader (uma unica invalidacao de cache). P12-P15 por conveniencia.
6. Porta 6 so como ultimo recurso.

Nada foi compilado nem testado nesta analise; tudo veio de leitura de codigo, `git show` no clone do fork e do nosso `logs\ultimo.log`. Os numeros marcados [medido] sao do autor do fork em outra maquina.
