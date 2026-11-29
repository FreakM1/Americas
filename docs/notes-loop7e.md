# Loop 7e notes: black ground (texture pass order and look cap), translator hand-offs

Nothing was run in the game. Checks: `cargo check -p victory-gpu`, one new unit test (passes). Gains are hypotheses.

## Implemented
- `VICTORY_TEXTURE_LOOK_ADAPT=1` (draw.rs `look_ms`): when `VICTORY_TEXTURE_LOOK_MS` is unset, the longest wait between looks at a
  slot with no memory is 1.5 s of the clock instead of up to 256 frames (30-50 s at 5-9 fps). `TEXTURE_LOOK_MS` still wins. Off by default.
- `VICTORY_DUE_ORDER=1` (draw.rs pass + `descriptor/host.rs::priority_permutation`): after the queue hands out the due slots, they are
  reordered by first-level size (small first, power-of-two classes, queue order kept inside a class); a big slot (> `VICTORY_DUE_SMALL_KB`,
  1024) is served after every `VICTORY_DUE_SHARE` (3) small ones so none starves. Sizes come from `placed_bytes_from(first_mip)`; slots
  with no placed view count as small. Not applied to bake passes. Cost: one view-table read per due slot. Test:
  `priority_order_is_a_permutation_with_a_share_for_big_slots`. Limit: unmapped or partly mapped slots count with their full size.
- Always on (identical behaviour): `HostHeap::make_listed` does one hash lookup per hit instead of two, and `keep_ref` compares the kept
  resource before cloning, so a hit takes no COM AddRef/Release (the per-entry clone was taken and dropped when unchanged).
- `shadow::buffers_changed()`: read-only accessor of the BUFFERS_CHANGED count (unused so far).

## Left out, with reasons
- Batching descriptor copies: the table loop is in draw.rs (the list translator, outside my scope). In a list's view heap the source slots are
  `at, at+1` (plain, twin) per view and the destinations `index` and `raw+index`, so neither side is contiguous: a batch needs
  `CopyDescriptors` with range arrays built in the loop; the saving per call is probably small. Hand-off for the translator owner.
- `shadow::found()` memo per list: `found()` already has a per-thread memo; a hit costs a Weak upgrade (one CAS), a fence and a second load.
  A per-list memo would still need a strong reference (an atomic increment) for the caller, and holding strong refs longer than the list
  blocks the `Arc::strong_count` checks that release copies (shadow.rs ~3241, 3281, 5939). Not worth it without a profile line.
- Low mips first for partly mapped textures (needs the host copy's first-level path), commit-pressure causes (see 7c).
